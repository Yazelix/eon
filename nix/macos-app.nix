# Eon's install phase links the bundle's CLI entry to the selected composition.
{ pkgs, version, nushellPackage, bashPackage, venusPackage, venusEnvironment, wrapperArgs, eonLaunchWrapper }:
let
  inherit (pkgs) lib;
  launcher = pkgs.rustPlatform.buildRustPackage {
    pname = "eon-macos-launcher";
    version = "0.1.0";
    src = lib.fileset.toSource {
      root = ../launcher;
      fileset = lib.fileset.unions [
        ../launcher/Cargo.toml
        ../launcher/Cargo.lock
        ../launcher/src/bin/eon-macos-launcher.rs
      ];
    };
    cargoLock.lockFile = ../launcher/Cargo.lock;
    cargoBuildFlags = [ "--bin" "eon-macos-launcher" ];
    cargoTestFlags = [ "--bin" "eon-macos-launcher" ];
    nativeCheckInputs = [ nushellPackage bashPackage ];
  };
  plist = pkgs.writeText "Eon-Info.plist" (lib.generators.toPlist { escape = true; } {
    CFBundleIdentifier = "com.yazelix.eon";
    CFBundleName = "Eon";
    CFBundleDisplayName = "Eon";
    CFBundlePackageType = "APPL";
    CFBundleExecutable = "Eon";
    CFBundleIconFile = "Eon.icns";
    CFBundleShortVersionString = version;
    CFBundleVersion = version;
    LSMinimumSystemVersion = "14.0";
    NSHighResolutionCapable = true;
  });
  probe = pkgs.writeShellScript "eon-app-probe" ''
    if [[ -v EON_APP_TEST_PATH && $PATH != "$EON_APP_TEST_PATH":* ]]; then
      echo 'dispatcher did not preserve the packaged and inherited PATH prefixes' >&2
      exit 1
    fi
    if [[ -v EON_LAUNCH_APP_VENUS ]]; then
      exec "$EON_LAUNCH_APP_VENUS" "$@"
    fi
    printf '%s\n' "$EON_VENUS"
  '';
  fixture = pkgs.runCommand "eon-app-cli-fixture" { nativeBuildInputs = [ pkgs.makeWrapper ]; } (''
    install -Dm555 ${probe} "$out/bin/eon"
  '' + eonLaunchWrapper {
    program = "${placeholder "out"}/bin/eon";
    environment.set.EON_VENUS = "${venusPackage}/bin/eon-venus";
    macosApp = true;
  });
in
pkgs.runCommand "eon-macos-app-${version}" { nativeBuildInputs = [ pkgs.makeWrapper ]; } (''
  app="$out/Applications/Eon.app/Contents"
  mkdir -p "$app/MacOS" "$app/Resources/bin"
  cp ${plist} "$app/Info.plist"
  cp ${launcher}/bin/eon-macos-launcher "$app/MacOS/Eon"
  cd "$app/MacOS"
  install -m 555 ${venusPackage}/bin/.eon-venus-wrapped .eon-venus-wrapped
  makeWrapper ./.eon-venus-wrapped eon-venus --inherit-argv0 ${wrapperArgs venusEnvironment}
  substituteInPlace eon-venus --replace-fail './.eon-venus-wrapped' ${lib.escapeShellArg "\${0%/*}/.eon-venus-wrapped"}
  for size in 16 32 48 128 256 512 1024; do
    ${pkgs.imagemagick}/bin/magick ${../assets/eon.png} \
      -filter Box -resize "''${size}x''${size}" "$TMPDIR/$size.png"
  done
  ${pkgs.libicns}/bin/png2icns "$app/Resources/Eon.icns" \
    "$TMPDIR/"{16,32,48,128,256,512,1024}.png
  test -s "$app/Resources/Eon.icns"
  test -x "$app/MacOS/Eon"
  cmp "$app/MacOS/.eon-venus-wrapped" ${venusPackage}/bin/.eon-venus-wrapped

  cd "$TMPDIR"
  package="$TMPDIR/fixture-package"
  installed="$package/Applications/Eon.app/Contents"
  mkdir -p "$installed"
  cp -R "$app/". "$installed"
  ln -s ${fixture}/bin "$package/bin"
  ln -s ../../../../../bin/eon "$installed/Resources/bin/eon"
  printf '%s' "$package/bin/eon" > "$installed/Resources/eon-command"
  rm "$installed/MacOS/.eon-venus-wrapped"
  cat > "$installed/MacOS/.eon-venus-wrapped" <<'EOF'
  #!${pkgs.runtimeShell}
  if [[ ''${1-} = late-failure ]]; then
    read -r -t 30 release || exit 2
    echo 'presenter failed after dispatch' >&2
    echo done >&4
    exit 7
  fi
  printf '%s\n' "''${0%/*}" "$#" "$@"
  EOF
  chmod +x "$installed/MacOS/.eon-venus-wrapped"
  # copyApps dereferences the CLI link because it points outside the app.
  copy="$TMPDIR/Copied Eon.app/Contents"
  mkdir -p "$copy"
  cp -RL "$installed/". "$copy"
  test -f "$copy/Resources/bin/eon"
  test ! -L "$copy/Resources/bin/eon"
  test "$(${fixture}/bin/eon)" = '${venusPackage}/bin/eon-venus'
  for contents in "$installed" "$copy"; do
    test "$("$contents/Resources/bin/eon")" = "$contents/MacOS"$'\n0'
  done
'' + lib.optionalString pkgs.stdenv.isLinux ''
  export XDG_STATE_HOME="$TMPDIR/app-state"
  export PATH="$TMPDIR/inherited-tools:$PATH"
  export EON_APP_TEST_PATH="$package/libexec/eon/bin:$package/bin:$TMPDIR/inherited-tools"
  for contents in "$installed" "$copy"; do
    test "$("$contents/MacOS/Eon")" = "$contents/MacOS"$'\n0'
    test "$("$contents/MacOS/Eon" 'one two' "" --)" = "$contents/MacOS"$'\n3\none two\n\n--'
  done
  mkfifo "$TMPDIR/release" "$TMPDIR/done"
  exec 3<> "$TMPDIR/release"
  exec 4<> "$TMPDIR/done"
  "$copy/MacOS/Eon" late-failure <&3
  echo release >&3
  read -r -t 30 -u 4 finished
  test "$finished" = done
  exec 3>&- 4>&-
  grep -qxF 'presenter failed after dispatch' "$XDG_STATE_HOME/eon/logs/app-launch.log"
'')
