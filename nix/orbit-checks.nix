# Orbit's checks (orbit/docs/DEVELOPMENT.md): the Bend laws, the generated
# boundary, the terminfo entry, the governance records, and the real-PTY
# checks. Each real-PTY check runs one test of the package's real-PTY test
# binary (orbit/tests/real_pty) against the package.
{
  pkgs,
  bend,
  lean4,
  orbitPackage,
  orbitStandalone,
  eonClosure,
  darwinTerminfo,
  orbitGovernance,
  rustToolchain,
}:
let
  inherit (pkgs) lib;
  inherit (lib) fileset;
  bendFiles = fileset.fileFilter (file: file.hasExt "bend") ../orbit/src;
  boundarySource = fileset.toSource {
    root = ../orbit;
    fileset = fileset.unions [
      ../orbit/tools/boundary.rs
      ../orbit/src/boundary.schema
      ../orbit/src/boundary.rs
      ../orbit/src/boundary.bend
    ];
  };
  workerSource = fileset.toSource {
    root = ../orbit;
    fileset = bendFiles;
  };
  lawSource = fileset.toSource {
    root = ../orbit;
    fileset = fileset.unions [
      ../orbit/LAWS.bend
      ../orbit/PROOF.bend
      ../orbit/proof
      bendFiles
    ];
  };
  bendttKernel = pkgs.runCommand "bendtt-kernel" { nativeBuildInputs = [ lean4 ]; } ''
    cp ${bend}/bend2/bendtt.lean bendtt.lean
    mkdir -p "$out/bin"
    lean -c bendtt.c bendtt.lean && leanc -O3 -DNDEBUG bendtt.c -o "$out/bin/bendtt"
    printf 'id : ∀x:<a, b> -> <a, b> = λx => x\n' > id.bendtt
    "$out/bin/bendtt" id.bendtt > id.log
    printf 'ALL PROOFS CHECK\n' | cmp - id.log
    printf 'bad_eq : {.a == .b : <a, b>} = {==}\n' > bad_eq.bendtt
    printf 'bad_dup : ∀f:(∀x:<a, b> -> <a, b>) -> ∀x:<a, b> -> <a, b> = λf => λx => (f (f x))\n' > bad_dup.bendtt
    for case in bad_eq bad_dup; do
      if "$out/bin/bendtt" "$case.bendtt" > "$case.log" 2>&1; then exit 1; fi
      grep -Fx 'SOME PROOFS FAIL' "$case.log"
    done
  '';
  bendProofRunner = pkgs.writeShellScript "orbit-bend-proof" ''
    export BEND_NO_TELEMETRY=1 BENDTT=${bendttKernel}/bin/bendtt
    export JSC_useConcurrentGC=false JSC_forceRAMSize=2147483648
    export PATH=${pkgs.bun}/bin
    exec bun ${bend}/bend2/main.ts "$@"
  '';
  lawSplit = pkgs.runCommandCC "orbit-laws-split" { nativeBuildInputs = [ pkgs.rustc ]; } ''
    rustc --edition=2024 -D warnings ${./orbit-laws-split.rs} -o "$out"
  '';
  # One proof at a time on the macos-15 runner.
  sensitivityMaxJobs = if pkgs.stdenv.isDarwin then "1" else "2";

  # The records orbit-governance reads: Orbit's contract and crate records,
  # and the shared tracker, whose beads may name contracts.
  governanceRecords = fileset.toSource {
    root = ../.;
    fileset = fileset.unions [
      ../orbit/docs
      ../.beads/issues.jsonl
    ];
  };

  # A worker generated from the schema plus one flag, compiled as
  # orbit/build.rs compiles the package's, for the schema-mismatch check.
  mismatchedWorker =
    pkgs.runCommandCC "eon-orbit-mismatched-worker"
      {
        nativeBuildInputs = [
          pkgs.bun
          pkgs.clang
          rustToolchain
        ];
        BEND_NO_TELEMETRY = "1";
      }
      ''
        cp -R ${workerSource}/src src
        chmod -R u+w src
        rustc --edition 2024 ${boundarySource}/tools/boundary.rs -o generate
        { cat ${boundarySource}/src/boundary.schema; echo 'flag 31 spare'; } > spare.schema
        ./generate spare.schema src
        (cd src && bun ${bend}/bend2/main.ts main.bend -o ../worker.c)
        clang -std=c11 -O2 ${lib.optionalString pkgs.stdenv.isLinux "-Wl,-z,noexecstack "}worker.c -lpthread -lm -o "$out"
      '';

  # A child script, orbit/tests/SCRIPT.sh, with a bash shebang.
  shellScript =
    script: pkgs.writeShellScript "orbit-${script}" (builtins.readFile (../orbit/tests + "/${script}.sh"));
  bash = "${pkgs.bash}/bin/bash";
  # nixpkgs builds no pgrep for macOS, and the real-PTY tests ask it only for
  # a process's children (`pgrep -P PID`).
  childPgrep = pkgs.writeShellScriptBin "pgrep" ''
    if [ "$#" != 2 ] || [ "$1" != -P ]; then
      echo "pgrep: only -P PID is supported" >&2
      exit 2
    fi
    ${pkgs.procps}/bin/ps -A -o pid= -o ppid= | ${pkgs.gawk}/bin/awk -v parent="$2" '$2 == parent { print $1 }'
  '';
  # Runs the real-PTY test NAME, with dashes as underscores. The child script,
  # orbit/tests/SCRIPT.sh, reaches the test in VARIABLE.
  realPtyCheck =
    {
      name,
      variable ? null,
      script ? "${name}-shell",
      timeout ? "15s",
      inputs ? [ ],
      env ? { },
      passthru ? { },
    }:
    lib.nameValuePair "orbit-${name}" (
      pkgs.runCommand "orbit-${name}"
        (
          {
            nativeBuildInputs =
              [ pkgs.procps ]
              ++ lib.optionals pkgs.stdenv.isDarwin [
                pkgs.lsof
                childPgrep
              ]
              ++ inputs;
            ORBIT_BIN = "${orbitPackage}/bin/eon-orbit";
            inherit passthru;
          }
          // lib.optionalAttrs (variable != null) {
            ${variable} = shellScript script;
          }
          // env
        )
        ''
          timeout ${timeout} ${orbitPackage.tests}/libexec/real-pty --ignored --exact \
            ${builtins.replaceStrings [ "-" ] [ "_" ] name} | tee test.log
          grep -q '^test result: ok. 1 passed;' test.log
          touch "$out"
        ''
    );
  # orbit-unreaped-stop checks Linux's ptrace stop, which macOS lacks.
  realPtyChecks = removeAttrs (builtins.listToAttrs (map realPtyCheck [
    {
      name = "lifecycle";
      variable = "PRESSURE_SHELL";
      script = "pressure-shell";
      timeout = "120s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "guardian-containment";
      timeout = "120s";
      env = {
        ORBIT_BASH = bash;
        IGNORE_HUP_SHELL = shellScript "ignore-hup-shell";
        FOREGROUND_SHELL = shellScript "foreground-job-shell";
      };
    }
    { name = "delayed-output"; variable = "DELAY_SHELL"; }
    {
      name = "request-half-close";
      env.ORBIT_BASH = bash;
    }
    { name = "detached-exit"; variable = "EXIT_SHELL"; }
    { name = "three-attach"; variable = "RECONNECT_SHELL"; }
    { name = "late-observer"; variable = "LATE_OBSERVER_SHELL"; }
    { name = "detached-observer"; variable = "DETACHED_OBSERVER_SHELL"; }
    { name = "synchronized-output"; variable = "SYNC_SHELL"; }
    { name = "held-attach"; variable = "HELD_ATTACH_SHELL"; timeout = "30s"; }
    { name = "history"; variable = "HISTORY_SHELL"; timeout = "30s"; }
    { name = "preview"; variable = "PREVIEW_SHELL"; timeout = "30s"; }
    { name = "scroll"; variable = "SCROLL_SHELL"; timeout = "60s"; }
    { name = "return-to-live"; variable = "LIVE_SHELL"; timeout = "120s"; }
    {
      name = "schema-mismatch";
      env.MISMATCHED_WORKER = mismatchedWorker;
      passthru.mismatchedWorker = mismatchedWorker;
    }
    { name = "paste-flood"; variable = "PASTE_SHELL"; timeout = "60s"; }
    { name = "terminal-replies"; variable = "REPLY_SHELL"; timeout = "30s"; }
    {
      name = "pixel-size";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-placements";
      timeout = "30s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-replacement";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-erase";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-scroll";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-screens";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-reattach";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-pressure";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-exit";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "kitty-cap";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "silent-peer";
      variable = "EXIT_SHELL";
      script = "detached-exit-shell";
      timeout = "30s";
    }
    { name = "pty-reopen"; variable = "REOPEN_SHELL"; timeout = "30s"; }
    { name = "descendant-exit"; timeout = "30s"; }
    { name = "unreaped-stop"; timeout = "30s"; }
    { name = "unsupported"; variable = "UNSUPPORTED_SHELL"; }
    {
      name = "interactive-pressure";
      variable = "INTERACTIVE_PRESSURE_SHELL";
      timeout = "90s";
    }
    {
      name = "job-control";
      timeout = "30s";
      env.ORBIT_BASH = bash;
    }
    { name = "key-live"; variable = "KEY_SHELL"; timeout = "30s"; }
    { name = "mouse"; variable = "MOUSE_SHELL"; timeout = "30s"; }
    { name = "slow-observer"; variable = "SLOW_SHELL"; timeout = "30s"; }
    {
      name = "observer-finish";
      variable = "SLOW_SHELL";
      script = "slow-observer-shell";
      timeout = "30s";
    }
    { name = "stale-socket"; variable = "STALE_SHELL"; timeout = "30s"; }
    { name = "clipboard"; variable = "CLIPBOARD_SHELL"; timeout = "30s"; }
    {
      name = "clipboard-pressure";
      variable = "CLIPBOARD_PRESSURE_SHELL";
      timeout = "60s";
    }
    { name = "command-line"; timeout = "30s"; }
    { name = "palette-reset"; timeout = "30s"; }
    { name = "selection"; variable = "SELECT_SHELL"; timeout = "30s"; }
    { name = "selection-tick"; variable = "TICK_SHELL"; timeout = "30s"; }
    { name = "refused-flush"; variable = "FLUSH_SHELL"; timeout = "60s"; }
    { name = "management-record"; timeout = "30s"; }
    { name = "management-lease"; timeout = "60s"; }
    {
      name = "program-status";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    { name = "attach-allow"; timeout = "30s"; }
    {
      name = "client-embed";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "visible-text";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "history-text";
      timeout = "120s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "lease-input";
      timeout = "60s";
      env.ORBIT_BASH = bash;
    }
    {
      name = "terminal-identity";
      variable = "IDENTITY_SHELL";
      timeout = "30s";
      inputs = [ pkgs.ncurses ];
    }
    {
      name = "stopped-client-exit";
      variable = "STOPPED_CLIENT_SHELL";
      timeout = "60s";
    }
  ])) (lib.optional (!pkgs.stdenv.isLinux) "orbit-unreaped-stop");
in
realPtyChecks
// {
  # With only the package's terminfo, `eon` resolves and `clear` emits
  # xterm-256color's sequence, which the entry inherits; without it, `eon` is
  # unknown, so no fallback hides a missing entry (ORB-C10).
  orbit-terminfo = pkgs.runCommand "orbit-terminfo" { nativeBuildInputs = [ pkgs.ncurses ]; } ''
    export HOME="$TMPDIR"
    unset TERMINFO
    TERMINFO_DIRS=${pkgs.ncurses}/share/terminfo tic -cx ${../orbit/terminfo/eon.terminfo} 2> tic.log
    test ! -s tic.log
    if env -u TERMINFO_DIRS infocmp -x eon; then exit 1; fi
    export TERMINFO_DIRS=${orbitPackage}/share/terminfo
    infocmp -x eon | tee infocmp.log
    grep -q '^eon|Eon terminal,$' infocmp.log
    TERM=eon tput clear > clear.out
    env -u TERMINFO_DIRS TERM=xterm-256color tput clear > expected.out
    test -s clear.out
    cmp clear.out expected.out
    ${lib.optionalString pkgs.stdenv.isLinux ''
      for style in 0 1 2 3 4 5; do
        TERM=eon tput Smulx "$style" > style.out
        printf '\033[4:%sm' "$style" > expected.out
        cmp style.out expected.out
      done
      for rgb in '0 0 0' '255 0 0' '0 255 0' '0 0 255' '255 255 255' '18 52 86'; do
        set -- $rgb
        TERM=eon tput Setulc "$(($1 * 65536 + $2 * 256 + $3))" > color.out
        printf '\033[58:2::%s:%s:%sm' "$1" "$2" "$3" > expected.out
        cmp color.out expected.out
      done
    ''}
    touch "$out"
  '';
  # `eon` is unknown until the standalone server starts, and only a child that
  # finds the package's entry and clears with it writes `passed`. The server
  # exits with its child's status (ORB-C10, ORB-C19).
  orbit-standalone-package =
    let
      child = pkgs.writeShellScript "orbit-standalone-child" ''
        exec 2> child.log
        set -eux
        test "$TERM $COLORTERM" = 'eon truecolor'
        test "$TERMINFO_DIRS" = ${orbitPackage}/share/terminfo
        infocmp -x eon > infocmp.log
        grep -q '^eon|Eon terminal,$' infocmp.log
        tput clear > clear.out
        env -u TERMINFO_DIRS TERM=xterm-256color tput clear > expected.out
        test -s clear.out
        cmp clear.out expected.out
        touch passing
        mv passing passed
      '';
    in
    pkgs.runCommand "orbit-standalone-package" { nativeBuildInputs = [ pkgs.ncurses ]; } ''
      test '${orbitStandalone.meta.mainProgram or ""}' = eon-orbit
      grep -qFx ${orbitPackage} ${eonClosure}/store-paths
      if grep -Fx ${orbitStandalone} ${eonClosure}/store-paths; then exit 1; fi
      export HOME="$TMPDIR/home"
      mkdir -m 700 "$HOME"
      cd "$HOME"
      unset TERMINFO TERMINFO_DIRS
      if infocmp -x eon; then exit 1; fi
      (
        timeout -k 5 30 ${lib.getExe orbitStandalone} serve "$HOME/orbit.sock" -- ${child} &
        trap 'kill -- "-$!" || :; wait "$!" || :; cat child.log' EXIT
        wait "$!"
        trap - EXIT
      )
      test -f passed
      touch "$out"
    '';
  # Darwin's entry is in the legacy format (magic 0432) within the legacy
  # reader's 4096 bytes, is the same file as 65/eon, and differs from the
  # Linux entry only in pairs and Linux's underline extensions (ORB-C10).
  orbit-terminfo-darwin = pkgs.runCommand "orbit-terminfo-darwin" {
    nativeBuildInputs = [ pkgs.ncurses ];
    passthru = { inherit darwinTerminfo; };
  } ''
    export HOME="$TMPDIR"
    unset TERMINFO TERMINFO_DIRS
    darwin=${darwinTerminfo}/share/terminfo
    test "$(od -An -tx1 -N2 "$darwin/e/eon")" = " 1a 01"
    test "$(stat -c %s "$darwin/e/eon")" -le 4096
    cmp "$darwin/e/eon" "$darwin/65/eon"
    tic -x -o linux ${../orbit/terminfo/eon.terminfo}
    infocmp -x -1 -A linux eon > linux.info
    infocmp -x -1 -A "$darwin" eon > darwin.info
    sed '/^#/d; /[[:space:]]pairs#/d; /[[:space:]]Smulx=/d; /[[:space:]]Setulc=/d' linux.info > linux.common
    sed '/^#/d; /[[:space:]]pairs#/d' darwin.info > darwin.common
    cmp linux.common darwin.common
    test "$(TERMINFO_DIRS="$darwin" TERM=eon tput pairs)" = 32767
    touch "$out"
  '';
  # The committed boundary is what its schema generates, so a schema edit
  # without regeneration fails here.
  orbit-boundary = pkgs.runCommandCC "orbit-boundary" { nativeBuildInputs = [ pkgs.rustc ]; } ''
    rustc --edition 2024 ${boundarySource}/tools/boundary.rs -o generate
    mkdir generated
    ./generate ${boundarySource}/src/boundary.schema generated
    diff -u ${boundarySource}/src/boundary.rs generated/boundary.rs
    diff -u ${boundarySource}/src/boundary.bend generated/boundary.bend
    touch "$out"
  '';
  # Orbit's contract and crate records are well formed, and no record or
  # bead names an unknown contract (orbit/docs/DEVELOPMENT.md#governance-check).
  orbit-governance = pkgs.runCommand "orbit-governance" { } ''
    set -o pipefail
    ${orbitGovernance}/bin/orbit-governance ${governanceRecords} | tee governance.log
    grep -Fx 'governance: ok' governance.log
    touch "$out"
  '';
  orbit-laws = pkgs.runCommandCC "orbit-laws" { nativeBuildInputs = [ pkgs.rustc ]; } ''
    rustc --edition=2024 -D warnings --test ${./orbit-laws-split.rs} -o unit
    ./unit
    ${lawSplit} ${lawSource} "$TMPDIR/slices" ${bendProofRunner}
    touch "$out"
  '';
  # Breaks each Orbit Bend policy module in writable scratch copies to confirm
  # PROOF.bend rejects every semantic mutation at its expected law and sentinel.
  orbit-laws-sensitivity =
    pkgs.runCommandCC "orbit-laws-sensitivity" { nativeBuildInputs = [ pkgs.rustc ]; } ''
      rustc --edition=2024 -D warnings --test ${./orbit-laws-sensitivity.rs} -o unit
      ./unit
      rustc --edition=2024 -D warnings ${./orbit-laws-sensitivity.rs} -o check
      ./check ${lawSplit} ${bendProofRunner} ${lawSource} ${sensitivityMaxJobs} > "$out"
      cat "$out"
    '';
}
