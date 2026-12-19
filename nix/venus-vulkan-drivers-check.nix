# Sandbox checks for the Vulkan-only Linux Mesa driver slice (`eon-r59ap`).
{ pkgs, venusVulkanDrivers, venusPackage, nvidiaIcdStager }:
let
  inherit (venusVulkanDrivers) llvmLib drivers driverNames drircDrivers layerNames;
  signalPatcher = pkgs.writeShellScript "signal-patcher" "kill -KILL $$";
  fullDiskPatcher = pkgs.writeShellScript "full-disk-patcher" "echo 'No space left on device' >&2; exit 1";
in pkgs.runCommand "eon-venus-vulkan-drivers-check" {
  nativeBuildInputs = [ pkgs.jq pkgs.patchelf pkgs.vulkan-tools pkgs.stdenv.cc pkgs.binutils ];
} ''
  shopt -s nullglob
  check_manifest() {
    local lib_path
    lib_path=$(jq -er "$2" "$1") || return 1
    [[ "$lib_path" == "${drivers}/lib/"* && -f "$lib_path" ]]
  }
  for d in ${pkgs.lib.escapeShellArgs driverNames}; do test -f "${drivers}/share/vulkan/icd.d/''${d}_icd.x86_64.json"; done
  for m in ${drivers}/share/vulkan/icd.d/*.json; do check_manifest "$m" '.ICD.library_path'; done
  for l in ${pkgs.lib.escapeShellArgs layerNames}; do test -f "${drivers}/share/vulkan/implicit_layer.d/$l.json"; done
  for m in ${drivers}/share/vulkan/implicit_layer.d/*.json; do check_manifest "$m" '.layer.library_path'; done
  printf '{"ICD":{"library_path":"%s/lib/missing.so"}}\n' "${drivers}" > "$TMPDIR/bad-icd.json"
  ! check_manifest "$TMPDIR/bad-icd.json" '.ICD.library_path' || { echo "manifest self-test failed" >&2; exit 1; }

  check_drirc() {
    local -a confs=("$1"/*.conf)
    (( ''${#confs[@]} > 0 )) || { echo "empty drirc.d: $1" >&2; return 1; }
    diff -rq "${pkgs.mesa}/share/drirc.d" "$1"
  }
  check_drirc "${drivers}/share/drirc.d"
  mkdir "$TMPDIR/empty-drirc"
  ! check_drirc "$TMPDIR/empty-drirc" || { echo "drirc self-test failed on empty dir" >&2; exit 1; }
  expected_drirc="${drivers}/share/drirc.d"
  for d in ${pkgs.lib.escapeShellArgs drircDrivers}; do
    so="${drivers}/lib/libvulkan_$d.so"
    mapfile -t offsets < <(LC_ALL=C grep -aobF "$expected_drirc" "$so" | cut -d: -f1)
    (( ''${#offsets[@]} == 1 )) || { echo "expected 1 patched drirc.d in $so, got ''${#offsets[@]}" >&2; exit 1; }
    nul=$(dd if="$so" bs=1 skip=$(( ''${offsets[0]} + ''${#expected_drirc} )) count=1 status=none | od -An -tu1 | tr -d '[:space:]')
    [[ "$nul" == "0" ]] || { echo "patched drirc.d in $so is not NUL-terminated (byte=$nul)" >&2; exit 1; }
  done

  llvm_checked=0
  check_elf() {
    local so=$1 src=''${2:-} rpath needed_list src_needed dir needed resolved
    rpath=$(patchelf --print-rpath "$so") || return 1
    needed_list=$(patchelf --print-needed "$so") || return 1
    [[ -n "$rpath" && "$rpath" != *: && -n "$needed_list" ]] || { echo "empty or trailing-colon RUNPATH/DT_NEEDED in $so" >&2; return 1; }
    if [[ -n "$src" ]]; then
      src_needed=$(patchelf --print-needed "$src") || return 1
      [[ "$needed_list" == "$src_needed" ]] || { echo "DT_NEEDED mismatch vs $src in $so" >&2; return 1; }
    fi
    local -a rdirs; IFS=: read -r -a rdirs <<< "$rpath"
    for dir in "''${rdirs[@]}"; do [[ -n "$dir" && -d "$dir" ]] || { echo "invalid RUNPATH '$dir' in $so" >&2; return 1; }; done
    while IFS= read -r needed; do
      [[ -n "$needed" ]] || return 1
      resolved=""
      for dir in "''${rdirs[@]}"; do if [[ -f "$dir/$needed" ]]; then resolved="$dir/$needed"; break; fi; done
      [[ -n "$resolved" ]] || { echo "unresolved DT_NEEDED $needed in $so" >&2; return 1; }
      if [[ "$needed" == libLLVM*.so* ]]; then
        [[ "$resolved" == "${llvmLib}/lib/$needed" ]] || { echo "LLVM $needed in $so resolved to $resolved, expected ${llvmLib}/lib/$needed" >&2; return 1; }
        llvm_checked=$(( llvm_checked + 1 ))
      fi
    done <<< "$needed_list"
  }
  driver_sos=(${drivers}/lib/*.so); llvm_sos=(${llvmLib}/lib/libLLVM.so.*)
  (( ''${#driver_sos[@]} > 0 && ''${#llvm_sos[@]} > 0 )) || { echo "missing slice .so or libLLVM.so.*" >&2; exit 1; }
  for so in "''${driver_sos[@]}"; do check_elf "$so" "${pkgs.mesa}/lib/$(basename "$so")"; done
  (( llvm_checked > 0 )) || { echo "expected at least one slice library to require libLLVM" >&2; exit 1; }
  for so in "''${llvm_sos[@]}"; do check_elf "$so"; done
  printf 'not-an-elf\n' > "$TMPDIR/corrupt.so"
  ! check_elf "$TMPDIR/corrupt.so" || { echo "elf self-test failed on corrupt ELF" >&2; exit 1; }
  cp --no-preserve=mode ${drivers}/lib/libVkLayer_MESA_anti_lag.so "$TMPDIR/bad-rpath.so"
  patchelf --set-rpath "$(patchelf --print-rpath "$TMPDIR/bad-rpath.so"):$TMPDIR/no-such-dir" "$TMPDIR/bad-rpath.so"
  ! check_elf "$TMPDIR/bad-rpath.so" || { echo "elf self-test failed on bad RUNPATH" >&2; exit 1; }
  cp --no-preserve=mode ${drivers}/lib/libVkLayer_MESA_anti_lag.so "$TMPDIR/bad-needed.so"
  patchelf --add-needed libmissing_selftest.so "$TMPDIR/bad-needed.so"
  ! check_elf "$TMPDIR/bad-needed.so" || { echo "elf self-test failed on missing DT_NEEDED" >&2; exit 1; }
  cp --no-preserve=mode ${drivers}/lib/libvulkan_radeon.so "$TMPDIR/dropped-llvm.so"
  patchelf --remove-needed "$(basename "''${llvm_sos[0]}")" "$TMPDIR/dropped-llvm.so"
  ! check_elf "$TMPDIR/dropped-llvm.so" ${pkgs.mesa}/lib/libvulkan_radeon.so || { echo "elf self-test failed on dropped LLVM" >&2; exit 1; }
  ! check_elf ${pkgs.mesa}/lib/libvulkan_radeon.so ${pkgs.mesa}/lib/libvulkan_radeon.so || { echo "elf self-test failed on non-vk-llvm" >&2; exit 1; }

  check_vk_fallback() {
    local out
    out=$(env -u VK_DRIVER_FILES -u VK_ICD_FILENAMES -u VK_ADD_DRIVER_FILES XDG_DATA_DIRS="$1" vulkaninfo --summary 2>"$TMPDIR/vk.err") || { cat "$TMPDIR/vk.err" >&2; return 1; }
    cat "$TMPDIR/vk.err" >&2; grep -q 'DRIVER_ID_MESA_LLVMPIPE' <<< "$out"
  }
  check_vk_fallback "${drivers}/share"
  if grep -qF 'Failed loading library' "$TMPDIR/vk.err"; then exit 1; elif (( $? != 1 )); then exit 1; fi
  cp -rL --no-preserve=mode ${drivers}/share "$TMPDIR/radv-broken"
  jq '.ICD.library_path = "${drivers}/lib/libvulkan_radeon_missing.so"' ${drivers}/share/vulkan/icd.d/radeon_icd.x86_64.json > "$TMPDIR/radv-broken/vulkan/icd.d/radeon_icd.x86_64.json"
  check_vk_fallback "$TMPDIR/radv-broken"
  grep -qF 'Failed loading library' "$TMPDIR/vk.err"
  cp -rL --no-preserve=mode ${drivers}/share "$TMPDIR/radv-absent"
  rm "$TMPDIR/radv-absent/vulkan/icd.d/radeon_icd.x86_64.json"
  check_vk_fallback "$TMPDIR/radv-absent"
  rm "$TMPDIR/radv-absent/vulkan/icd.d/lvp_icd.x86_64.json"
  ! check_vk_fallback "$TMPDIR/radv-absent" || { echo "fallback self-test failed with lavapipe removed" >&2; exit 1; }

  grep -qF "XDG_DATA_DIRS='${drivers}/share'" ${venusPackage}/bin/eon-venus
  # Exercise the packaged stager against real ELF version requirements,
  # without relying on a GPU in the build sandbox.
  stage() {
    local mode=$1
    shift
    ${nvidiaIcdStager}/bin/eon-nvidia-icd "$mode" "$host" "$@"
  }
  reason() { stage diagnose | jq -er .fallback_reason; }
  host="$TMPDIR/nvidia-host"
  libs="$host/usr/lib64"
  export XDG_CACHE_HOME="$TMPDIR/nvidia-cache"
  mkdir -p "$libs" "$host/etc/vulkan/icd.d" "$host/sys/module/nvidia" "$host/dev" "$host/run"
  export XDG_DATA_DIRS="$host/usr/share"
  unset VK_DRIVER_FILES VK_ICD_FILENAMES VK_ADD_DRIVER_FILES
  printf '{"file_format_version":"1.0.1","ICD":{"library_path":"libGLX_nvidia.so.0","api_version":"1.3.0"}}\n' \
    > "$host/etc/vulkan/icd.d/nvidia_icd.json"
  printf '%s\n' 'void driver_symbol(void) {}' > "$TMPDIR/driver.c"
  printf '%s\n' 'extern void driver_symbol(void); extern int puts(const char *); void consumer(void) { driver_symbol(); puts("fixture"); }' > "$TMPDIR/icd.c"
  fixture() {
    local version=$1 requirement=$2
    printf '%s { global: driver_symbol; };\n' "$requirement" > "$TMPDIR/driver.map"
    cc -shared -fPIC -nostdlib "$TMPDIR/driver.c" \
      -Wl,--version-script="$TMPDIR/driver.map",-soname,"libnvidia-glsi.so.$version" \
      -o "$libs/libnvidia-glsi.so.$version"
    cc -shared -fPIC "$TMPDIR/icd.c" \
      -Wl,-soname,libGLX_nvidia.so.0 -L"$libs" -l:libnvidia-glsi.so."$version" \
      -o "$libs/libGLX_nvidia.so.$version"
    ln -sfn "libGLX_nvidia.so.$version" "$libs/libGLX_nvidia.so.0"
    printf '%s\n' "$version" > "$host/sys/module/nvidia/version"
  }

  fixture 123.4 GLIBC_2.2.5
  # A malformed or missing ICD and a 32-bit multilib manifest must not
  # hide a compatible 64-bit driver.
  manifest="$host/etc/vulkan/icd.d/nvidia_icd.json"
  mv "$manifest" "$manifest.save"
  printf 'bad JSON' > "$manifest"
  touch "$host/dev/nvidiactl"
  test "$(reason)" = invalid_host_icd
  mv "$manifest.save" "$manifest"
  mv "$libs/libGLX_nvidia.so.0" "$libs/libGLX_nvidia.so.0.save"
  test "$(reason)" = missing_host_dso
  mv "$libs/libGLX_nvidia.so.0.save" "$libs/libGLX_nvidia.so.0"
  patchelf --add-needed libmissing_fixture.so "$libs/libGLX_nvidia.so.123.4"
  test "$(reason)" = missing_host_dso
  patchelf --remove-needed libmissing_fixture.so "$libs/libGLX_nvidia.so.123.4"
  mkdir -p "$host/usr/lib"
  printf '.text\n.globl stub\nstub: ret\n' > "$TMPDIR/elf32.S"
  as --32 "$TMPDIR/elf32.S" -o "$TMPDIR/elf32.o"
  ld -m elf_i386 -shared "$TMPDIR/elf32.o" -o "$host/usr/lib/libGLX_nvidia.so.123.4"
  ln -s libGLX_nvidia.so.123.4 "$host/usr/lib/libGLX_nvidia.so.0"
  mv "$manifest" "$host/etc/vulkan/icd.d/nvidia_icd.x86_64.json"
  printf '{"file_format_version":"1.0.1","ICD":{"library_path":"/usr/lib/libGLX_nvidia.so.0","api_version":"1.3.0"}}\n' \
    > "$host/etc/vulkan/icd.d/nvidia_icd.i686.json"
  mv "$host/etc/vulkan/icd.d/nvidia_icd.x86_64.json" "$manifest.save"
  test "$(reason)" = invalid_host_dso
  mv "$manifest.save" "$host/etc/vulkan/icd.d/nvidia_icd.x86_64.json"
  test "$(reason)" = cache_not_staged
  # Prefer the 64-bit manifest even when an earlier directory has a multilib
  # manifest with an ambiguous, architecture-neutral library basename.
  (
    export XDG_CACHE_HOME="$TMPDIR/multilib-cache"
    mkdir -p "$host/usr/share/vulkan/icd.d"
    mv "$host/etc/vulkan/icd.d/nvidia_icd.x86_64.json" "$host/usr/share/vulkan/icd.d/"
    i686="$host/etc/vulkan/icd.d/nvidia_icd.i686.json"
    mv "$i686" "$TMPDIR/i686-save"
    jq '.ICD.library_path = "libGLX_nvidia.so.0" | .ICD.api_version = "1.0.0"' "$TMPDIR/i686-save" > "$i686"
    multilib=$(stage prepare)
    test "$(jq -r .ICD.api_version "$multilib/share/vulkan/icd.d/nvidia_icd.json")" = 1.3.0
    mv "$TMPDIR/i686-save" "$i686"
    mv "$host/usr/share/vulkan/icd.d/nvidia_icd.x86_64.json" "$host/etc/vulkan/icd.d/"
  )
  rm "$host/dev/nvidiactl"
  test "$(reason)" = missing_nvidia_device
  test "$(stage prepare)" = -
  test ! -e "$XDG_CACHE_HOME"
  touch "$host/dev/nvidiactl"
  touch "$host/etc/NIXOS"
  test "$(reason)" = nixos
  test -z "$(stage prepare)"
  rm "$host/etc/NIXOS"
  mkdir "$host/run/opengl-driver"
  test "$(reason)" = nixos
  rmdir "$host/run/opengl-driver"
  for variable in VK_DRIVER_FILES VK_ICD_FILENAMES VK_ADD_DRIVER_FILES; do
    export "$variable=${drivers}/share/vulkan/icd.d/intel_icd.x86_64.json"
    test "$(reason)" = nix_vulkan_override
    test -z "$(stage prepare)"
    unset "$variable"
  done
  test "$(reason)" = cache_not_staged
  test ! -e "$XDG_CACHE_HOME"

  fixture 123.5 GLIBC_PRIVATE
  test "$(stage prepare)" = -
  test "$(reason)" = glibc_private_needed
  fixture 123.6 GLIBC_99.0
  test "$(stage prepare)" = -
  test "$(reason)" = glibc_version_above_nix
  fixture 123.6 GLIBC_ABI_UNKNOWN_TEST
  test "$(reason)" = glibc_version_above_nix
  fixture 123.6 GLIBC_ABI_GNU2_TLS
  test "$(reason)" = cache_not_staged
  test ! -e "$XDG_CACHE_HOME"

  fixture 123.7 GLIBC_ABI_DT_RELR
  test "$(reason)" = cache_not_staged
  mkdir -m 0777 "$XDG_CACHE_HOME"
  chmod 777 "$XDG_CACHE_HOME"
  test "$(reason)" = unsafe_cache_dir
  rmdir "$XDG_CACHE_HOME"
  (
    export XDG_CACHE_HOME="$TMPDIR/cache-parent"
    mkdir -p "$XDG_CACHE_HOME/eon"
    chmod 755 "$XDG_CACHE_HOME/eon"
    test "$(reason)" = unsafe_cache_dir
    chmod 700 "$XDG_CACHE_HOME/eon"
    chmod 775 "$XDG_CACHE_HOME"
    ln -s "$XDG_CACHE_HOME" "$TMPDIR/cache-link"
    export XDG_CACHE_HOME="$TMPDIR/cache-link/"
    linked=$(stage prepare)
    [[ "$linked" == "$TMPDIR/cache-parent/eon/nvidia-icd/"* ]]
    test "$(stage diagnose | jq -r .state)" = staged
    # The first launch may create its cache base under a symlinked ancestor.
    export XDG_CACHE_HOME="$TMPDIR/cache-link/new-base"
    cold=$(stage prepare)
    [[ "$cold" == "$TMPDIR/cache-parent/new-base/eon/nvidia-icd/"* ]]
    test "$(stage prepare)" = "$cold"
    test "$(stage diagnose | jq -r .state)" = staged
  )
  # A user-private group umask must not make a new cache parent unsafe.
  original_umask=$(umask)
  umask 0002
  stage prepare > "$TMPDIR/stage-one" &
  first_pid=$!
  stage prepare > "$TMPDIR/stage-two" &
  second_pid=$!
  wait "$first_pid"
  wait "$second_pid"
  umask "$original_umask"
  cmp "$TMPDIR/stage-one" "$TMPDIR/stage-two"
  first=$(cat "$TMPDIR/stage-one")
  test -d "$first"
  test "$(stat -c %a "$XDG_CACHE_HOME/eon/nvidia-icd")" = 700
  test "$(stat -c %a "$XDG_CACHE_HOME")" = 700
  test "$(stat -c %a "$first")" = 700
  test "$(jq -r .ICD.library_path "$first/share/vulkan/icd.d/nvidia_icd.json")" = "$first/libGLX_nvidia.so.0"
  rpath=$(patchelf --print-rpath "$first/libGLX_nvidia.so.0")
  [[ "$rpath" == "$first:"* && "$rpath" != *:/usr/lib* ]]
  test "$(stage diagnose | jq -r .state)" = staged
  test "$(stage diagnose | jq -r .driver_version)" = 123.7
  test "$(stage prepare)" = "$first"
  test "$(find "$XDG_CACHE_HOME/eon/nvidia-icd" -maxdepth 1 -type d -name '.stage-*' | wc -l)" = 0

  # Same driver and runpath, even from a different helper executable.
  cp ${nvidiaIcdStager}/libexec/eon-nvidia-icd "$TMPDIR/rebuilt-stager"
  copied_stage() {
    "$TMPDIR/rebuilt-stager" "$1" "$host" "''${rpath#*:}" \
      ${pkgs.lib.escapeShellArg pkgs.glibc.version} ${pkgs.patchelf}/bin/patchelf \
      ${pkgs.binutils}/bin/readelf
  }
  test "$(copied_stage prepare)" = "$first"

  # LD_PRELOAD is mapped before main. A FIFO synchronizes with the holder
  # without a scheduling-sensitive polling deadline.
  cat > "$TMPDIR/holder.c" <<'EOF'
  #include <stdio.h>
  #include <sys/prctl.h>
  #include <unistd.h>
  int main(int argc, char **argv) {
      if (argc > 1 && prctl(PR_SET_DUMPABLE, 0, 0, 0, 0)) return 1;
      puts("ready");
      fflush(stdout);
      pause();
  }
  EOF
  cc "$TMPDIR/holder.c" -o "$TMPDIR/holder"
  mkfifo "$TMPDIR/holder-ready"
  start_holder() {
    local preload=$1 ready
    shift
    LD_PRELOAD="$preload" "$TMPDIR/holder" "$@" > "$TMPDIR/holder-ready" &
    holder_pid=$!
    read -r ready < "$TMPDIR/holder-ready"
    test "$ready" = ready
  }
  stop_holder() {
    kill "$holder_pid"
    wait "$holder_pid" || true
  }
  # An active mapping protects the old generation across the driver upgrade.
  start_holder "$first/libGLX_nvidia.so.0"
  grep -Fq "$first/" "/proc/$holder_pid/maps"
  printf '%s\n' 123.8 > "$host/sys/module/nvidia/version"
  test "$(stage prepare)" = -
  test "$(reason)" = driver_version_mismatch
  fixture 123.8 GLIBC_2.2.5
  second=$(stage prepare)
  test "$first" != "$second"
  test -f "$first/libGLX_nvidia.so.0"
  test -f "$second/libGLX_nvidia.so.0"
  stop_holder
  fixture 123.9 GLIBC_2.2.5
  mkdir "$XDG_CACHE_HOME/eon/nvidia-icd/.stage-999999999-0"
  touch "$XDG_CACHE_HOME/eon/nvidia-icd/failure-old"
  third=$(stage prepare)
  test -f "$third/libGLX_nvidia.so.0"
  test ! -e "$first"
  test ! -e "$second"
  test ! -e "$XDG_CACHE_HOME/eon/nvidia-icd/.stage-999999999-0"
  test ! -e "$XDG_CACHE_HOME/eon/nvidia-icd/failure-old"
  rm "$third/libGLX_nvidia.so.0"
  test "$(reason)" = invalid_cache
  test "$(stage prepare)" = "$third"
  test -f "$third/libGLX_nvidia.so.0"

  # Unrelated non-dumpable desktop processes do not hold generations alive.
  start_holder "" nondump
  fixture 124.0 GLIBC_2.2.5
  fourth=$(stage prepare)
  test ! -e "$third"
  test -f "$fourth/libGLX_nvidia.so.0"

  # The same non-dumpable process now holds a lease without any NVIDIA mapping.
  root="$XDG_CACHE_HOME/eon/nvidia-icd"
  test "$(stage prepare "$holder_pid")" = "$fourth"
  lease_files=("$root/lease-$(basename "$fourth")-$holder_pid-"*)
  test "''${#lease_files[@]}" = 1
  held_lease="''${lease_files[0]}"
  rm "$fourth/libGLX_nvidia.so.0"
  test "$(stage prepare "$holder_pid")" = "$fourth"
  damaged=("$root/.damaged-$(basename "$fourth")-"*)
  test "''${#damaged[@]}" = 1
  fixture 124.1 GLIBC_2.2.5
  fifth=$(stage prepare)
  test -f "$fifth/libGLX_nvidia.so.0"
  test -f "$fourth/libGLX_nvidia.so.0"
  test -d "''${damaged[0]}"
  test -f "$held_lease"
  stop_holder
  fixture 124.2 GLIBC_2.2.5
  sixth=$(stage prepare)
  test -f "$sixth/libGLX_nvidia.so.0"
  test ! -e "$fourth"
  test ! -e "''${damaged[0]}"
  test ! -e "$held_lease"
  test ! -e "$fifth"

  # A warm launch also sweeps dead leases before adding its own lease.
  start_holder ""
  test "$(stage prepare "$holder_pid")" = "$sixth"
  warm_leases=("$root/lease-$(basename "$sixth")-$holder_pid-"*)
  test "''${#warm_leases[@]}" = 1
  stop_holder
  test -f "''${warm_leases[0]}"
  test "$(stage prepare)" = "$sixth"
  test ! -e "''${warm_leases[0]}"

  # Use the same real ELF and runtime inputs with an unavailable patcher.
  patcher_stage() {
    ${nvidiaIcdStager}/libexec/eon-nvidia-icd "$1" "$host" "''${rpath#*:}" \
      ${pkgs.lib.escapeShellArg pkgs.glibc.version} "$2" \
      ${pkgs.binutils}/bin/readelf
  }
  (
    export XDG_CACHE_HOME="$TMPDIR/nvidia-patcher-failure"
    test "$(patcher_stage prepare ${pkgs.coreutils}/bin/false)" = -
    test "$(stage diagnose | jq -r .fallback_reason)" = patchelf_failed
    failures=("$XDG_CACHE_HOME/eon/nvidia-icd/failure-"*)
    test "''${#failures[@]}" = 1
    test "$(copied_stage prepare)" = -
    test "$(find "$XDG_CACHE_HOME/eon/nvidia-icd" -mindepth 1 -maxdepth 1 -type d | wc -l)" = 0
  )
  (
    export XDG_CACHE_HOME="$TMPDIR/nvidia-patcher-retry"
    for patcher in ${signalPatcher} ${fullDiskPatcher} "$TMPDIR/missing-patcher"; do
      test "$(patcher_stage prepare "$patcher")" = -
      failures=("$XDG_CACHE_HOME/eon/nvidia-icd/failure-"*)
      test "''${#failures[@]}" = 0
    done
    recovered=$(copied_stage prepare)
    test -f "$recovered/libGLX_nvidia.so.0"
  )
  chmod 755 "$XDG_CACHE_HOME/eon/nvidia-icd"
  test "$(stage prepare)" = -
  test "$(reason)" = unsafe_cache_dir
  chmod 700 "$XDG_CACHE_HOME/eon/nvidia-icd"
  mv "$XDG_CACHE_HOME/eon/nvidia-icd" "$XDG_CACHE_HOME/eon/old"
  ln -s old "$XDG_CACHE_HOME/eon/nvidia-icd"
  test "$(stage prepare)" = -
  test "$(reason)" = unsafe_cache_dir

  # The cached NVIDIA DSOs may link X11, while Venus itself retains its
  # native Wayland boundary.
  readelf -d ${venusPackage}/bin/.eon-venus-wrapped > "$TMPDIR/venus-needed"
  if grep -E 'NEEDED.*lib(X11|Xext|xcb)' "$TMPDIR/venus-needed"; then exit 1; fi
  ${venusPackage}/bin/eon-venus --eon-nvidia-diagnose | jq -e '.state == "not-applicable"'
  touch "$out"
''
