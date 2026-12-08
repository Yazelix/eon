# Vulkan-only x86_64-linux Mesa driver slice for Venus (`eon-r59ap`).
#
# Method: slice prebuilt cache.nixos.org `pkgs.mesa` and its `llvm` lib output into
# two `runCommand` derivations (`llvmLib` + `drivers`) so Mesa updates do not churn
# `libLLVM.so` on Cachix and nixpkgs bumps avoid from-source Mesa/LLVM rebuilds
# (`mesa.override`). Keeps the 6 x86_64 Vulkan ICDs (dzn/WSL2 excluded per Platform
# Discipline), 2 implicit layers, and `drirc.d`. Rewrites `.rodata` `drirc.d` in-place
# after `patchelf` rather than `removeReferencesTo` + `DRIRC_CONFIGDIR`, because
# `nix/bundle-relink.nix` filters excluded paths only from `prefix` vars, not `set`.
{ pkgs }:
let
  inherit (pkgs) lib;
  mesaLlvm =
    lib.findFirst (i: i != null && (i.pname or "") == "llvm")
      (throw "pkgs.mesa.buildInputs has no llvm package")
      pkgs.mesa.buildInputs;
  mesaLlvmLib = mesaLlvm.lib;
  sliceName = "vk-${pkgs.mesa.version}";
  driverNames = [ "intel" "intel_hasvk" "radeon" "nouveau" "virtio" "lvp" ];
  drircDrivers = [ "intel" "intel_hasvk" "radeon" "nouveau" "virtio" ];
  layerNames = [ "VkLayer_MESA_device_select" "VkLayer_MESA_anti_lag" ];
  forbiddenPaths = map (p: builtins.unsafeDiscardStringContext (toString p)) [
    pkgs.mesa
    mesaLlvmLib
  ];

  llvmLib = pkgs.runCommand "vk-llvm-${mesaLlvm.version}" {
    disallowedRequisites = [ mesaLlvmLib ];
  } ''
    shopt -s nullglob
    regular=()
    for f in ${mesaLlvmLib}/lib/libLLVM.so.*; do
      [[ -f "$f" && ! -L "$f" ]] && regular+=("$f")
    done
    (( ''${#regular[@]} == 1 )) || { echo "expected 1 regular libLLVM.so.*, got ''${#regular[@]}" >&2; exit 1; }
    mkdir -p "$out/lib"
    cp --preserve=mode "''${regular[0]}" "$out/lib/"
  '';

  drivers =
    assert lib.assertMsg (builtins.stringLength sliceName <= builtins.stringLength pkgs.mesa.name)
      "slice name ${sliceName} must not exceed ${pkgs.mesa.name} for in-place drirc.d patching";
    pkgs.runCommand sliceName {
      nativeBuildInputs = [ pkgs.jq pkgs.patchelf ];
      disallowedRequisites = [ pkgs.mesa mesaLlvmLib ];
    } ''
      mkdir -p "$out/lib" "$out/share/vulkan/icd.d" "$out/share/vulkan/implicit_layer.d" "$out/share/drirc.d"
      for d in ${lib.escapeShellArgs driverNames}; do
        cp --preserve=mode "${pkgs.mesa}/lib/libvulkan_$d.so" "$out/lib/"
        jq --arg old "${pkgs.mesa}/lib/libvulkan_$d.so" --arg new "$out/lib/libvulkan_$d.so" \
          'if .ICD.library_path != $old then error("unexpected ICD library_path: \(.ICD.library_path)") else .ICD.library_path = $new end' \
          "${pkgs.mesa}/share/vulkan/icd.d/''${d}_icd.x86_64.json" \
          > "$out/share/vulkan/icd.d/''${d}_icd.x86_64.json"
      done
      for l in ${lib.escapeShellArgs layerNames}; do
        cp --preserve=mode "${pkgs.mesa}/lib/lib$l.so" "$out/lib/"
        jq --arg old "${pkgs.mesa}/lib/lib$l.so" --arg new "$out/lib/lib$l.so" \
          'if .layer.library_path != $old then error("unexpected layer library_path: \(.layer.library_path)") else .layer.library_path = $new end' \
          "${pkgs.mesa}/share/vulkan/implicit_layer.d/$l.json" \
          > "$out/share/vulkan/implicit_layer.d/$l.json"
      done
      cp -rP --preserve=mode "${pkgs.mesa}/share/drirc.d/." "$out/share/drirc.d/"

      # Rewrite RUNPATH before scanning .rodata offsets so patchelf cannot shift them.
      old_llvm="${mesaLlvmLib}/lib"
      new_llvm="${llvmLib}/lib"
      for so in "$out"/lib/*.so; do
        rpath=$(patchelf --print-rpath "$so")
        if [[ ":$rpath:" == *":$old_llvm:"* ]]; then
          chmod u+w "$so"
          patchelf --set-rpath "''${rpath//"$old_llvm"/"$new_llvm"}" "$so"
        fi
      done

      old_drirc="${pkgs.mesa}/share/drirc.d"
      new_drirc="$out/share/drirc.d"
      (( ''${#new_drirc} <= ''${#old_drirc} ))
      pad_len=$(( ''${#old_drirc} - ''${#new_drirc} ))
      for d in ${lib.escapeShellArgs drircDrivers}; do
        so="$out/lib/libvulkan_$d.so"
        chmod u+w "$so"
        mapfile -t offsets < <(LC_ALL=C grep -aobF "$old_drirc" "$so" | cut -d: -f1)
        (( ''${#offsets[@]} == 1 )) || { echo "expected 1 drirc.d ref in $so, got ''${#offsets[@]}" >&2; exit 1; }
        off="''${offsets[0]}"
        nul=$(dd if="$so" bs=1 skip=$(( off + ''${#old_drirc} )) count=1 status=none | od -An -tu1 | tr -d '[:space:]')
        [[ "$nul" == "0" ]] || { echo "drirc.d ref in $so at $off is not NUL-terminated (byte=$nul)" >&2; exit 1; }
        { printf '%s' "$new_drirc"; head -c "$pad_len" /dev/zero; } | dd of="$so" bs=1 seek="$off" conv=notrunc status=none
      done
      chmod u-w "$out"/lib/*.so
    '';
in
{ inherit llvmLib drivers forbiddenPaths driverNames drircDrivers layerNames; }
