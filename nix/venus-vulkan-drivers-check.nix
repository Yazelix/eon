# Sandbox checks for the Vulkan-only Linux Mesa driver slice (`eon-r59ap`).
{ pkgs, venusVulkanDrivers, venusPackage }:
let inherit (venusVulkanDrivers) llvmLib drivers driverNames drircDrivers layerNames;
in pkgs.runCommand "eon-venus-vulkan-drivers-check" {
  nativeBuildInputs = [ pkgs.jq pkgs.patchelf pkgs.vulkan-tools ];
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
  touch "$out"
''
