# Checks the full product's managed command PATH and shells (Nushell and Bash)
# as packaged, including host mise activation against a fake mise.
{
  pkgs,
  eonPackage,
  # A real Atuin with a PTY proxy, evaluated on Linux alone.
  proxyAtuin,
}:
let
  shellPromptCheck = pkgs.runCommandCC "eon-shell-prompt-check" { nativeBuildInputs = [ pkgs.rustc ]; } ''
    rustc --edition=2024 -D warnings ${./managed-shell-check.rs} -o "$out"
  '';
  starshipBashCheck = pkgs.writeText "eon-starship-check.bash" ''
    set -e
    starship_precmd
    [[ -n $PS1 && $PS1 != $'\n'* ]]
    [[ -z ''${STARSHIP_CONFIG+x} ]]
    if ${pkgs.coreutils}/bin/env | ${pkgs.gnugrep}/bin/grep -q '^STARSHIP_CONFIG='; then exit 1; fi

    printf 'format = "from-home"\n' > "$HOME/.config/starship.toml"
    starship_precmd
    [[ $PS1 == $'\nfrom-home' ]]
    printf 'format = "from-explicit"\n' > "$HOME/explicit starship.toml"
    export STARSHIP_CONFIG="$HOME/explicit starship.toml"
    starship_precmd
    [[ $PS1 == $'\nfrom-explicit' ]]
    STARSHIP_CONFIG=""
    starship_precmd
    [[ $PS1 == $'\n'* ]]
    STARSHIP_CONFIG="$HOME/missing.toml"
    starship_precmd
    [[ $PS1 == $'\n'* ]]

    unset STARSHIP_CONFIG
    ${pkgs.coreutils}/bin/rm "$HOME/.config/starship.toml" "$HOME/explicit starship.toml"
    starship_precmd
    [[ -n $PS1 && $PS1 != $'\n'* ]]
    [[ -z ''${STARSHIP_CONFIG+x} ]]
  '';
  starshipNuCheck = pkgs.writeText "eon-starship-check.nu" ''
    use std/assert
    $env.CMD_DURATION_MS = "0"
    let prompt = do $env.PROMPT_COMMAND
    assert ($prompt | is-not-empty)
    assert (not ($prompt | str starts-with (char newline)))
    assert ('STARSHIP_CONFIG' not-in $env)
    assert (not (^${pkgs.coreutils}/bin/env | lines | any { str starts-with 'STARSHIP_CONFIG=' }))

    let home_config = $env.HOME | path join .config starship.toml
    'format = "from-home"' | save $home_config
    assert equal (do $env.PROMPT_COMMAND) "\nfrom-home"
    let explicit_config = $env.HOME | path join 'explicit starship.toml'
    'format = "from-explicit"' | save $explicit_config
    $env.STARSHIP_CONFIG = $explicit_config
    assert equal (do $env.PROMPT_COMMAND) "\nfrom-explicit"
    $env.STARSHIP_CONFIG = ""
    assert ((do $env.PROMPT_COMMAND) | str starts-with (char newline))
    $env.STARSHIP_CONFIG = ($env.HOME | path join missing.toml)
    assert ((do $env.PROMPT_COMMAND) | str starts-with (char newline))

    hide-env STARSHIP_CONFIG
    rm $home_config $explicit_config
    let prompt = do $env.PROMPT_COMMAND
    assert ($prompt | is-not-empty)
    assert (not ($prompt | str starts-with (char newline)))
    assert ('STARSHIP_CONFIG' not-in $env)
  '';
  # A host mise that activates only Bash and Nushell, or fails when asked.
  fakeMise = pkgs.writeShellScriptBin "mise" ''
    if [[ -n ''${FAKE_MISE_FAIL-} ]]; then
      echo 'export EON_MISE_PROBE=failed'
      exit 1
    fi
    case "$*" in
      "activate bash") echo '_mise_hook() { :; }; export EON_MISE_PROBE=bash' ;;
      "activate nu")
        echo 'export-env { $env.EON_MISE_PROBE = "nu" }'
        echo 'def --env mise_hook [] { $env.EON_MISE_HOOK = "ran" }'
        echo 'export def main [] {}'
        ;;
      *) exit 1 ;;
    esac
  '';
  # A host Atuin that records each call. Its init script sets a marker, and
  # breaks as FAKE_ATUIN asks; uuid and init come from the bundled Atuin.
  fakeAtuin = pkgs.writeShellScript "atuin" ''
    printf '%s|%s\n' "''${ATUIN_NOBIND-bind}" "$*" >> "$HOME/atuin-calls"
    case $1 in
      init)
        ${pkgs.coreutils}/bin/env | ${pkgs.gnugrep}/bin/grep -E '^(EON_|TERMINFO)' > "$HOME/atuin-env"
        case ''${FAKE_ATUIN-} in
          fail) echo broken >&2; exit 1 ;;
          slow) ${pkgs.coreutils}/bin/sleep .7 ;;&
          slow | old) [[ $* != *--disable-ai ]] || { echo "error: unexpected argument '--disable-ai' found" >&2; exit 2; } ;;
          empty) exit 0 ;;
          binary) printf '\377'; exit ;;
          large) exec ${pkgs.coreutils}/bin/head -c 2000000 /dev/zero ;;
          hang) exec ${pkgs.coreutils}/bin/sleep 60 ;;
        esac
        if [[ $2 == nu ]]; then echo '$env.EON_ATUIN_PROBE = "host"'; else echo EON_ATUIN_PROBE=host; fi ;;
      uuid) ;;
      search) printf '%s' "$PATH" > "$HOME/atuin-search-path"; exit ;;
      *) exit ;;
    esac
    exec ${eonPackage}/libexec/eon/atuin-fallback/atuin "$@"
  '';
in
pkgs.runCommand "eon-managed-command-path-check" { } ''
  fail() {
    echo "managed-command-path: $*" >&2
    exit 1
  }
  export HOME="$TMPDIR" EON_CONFIG_HOME="$TMPDIR/config" PATH=${eonPackage}/libexec/eon/bin
  # Model the PATH left by a system bashrc that discarded Runtime's prefix.
  PATH=/usr/bin:/bin ${pkgs.bashInteractive}/bin/bash \
    --rcfile ${eonPackage}/libexec/eon/shell/eon.bashrc -i -c \
    'test "$(command -v eon)" = "${eonPackage}/libexec/eon/shell/../bin/eon" && test "$(command -v hx)" = "${eonPackage}/libexec/eon/shell/../bin/hx"' \
    || fail "managed Bash did not restore Eon's commands after system startup"
  EON_SESSION_BIN=${eonPackage}/libexec/eon/bin \
    PATH=${eonPackage}/libexec/eon/bin:/usr/bin:/bin ${pkgs.bashInteractive}/bin/bash \
    --rcfile ${eonPackage}/libexec/eon/shell/eon.bashrc -i -c '
      expected=$(${pkgs.coreutils}/bin/realpath -m "$EON_SESSION_BIN")
      IFS=: read -ra entries <<< "$PATH"
      count=0
      for entry in "''${entries[@]}"; do
        if [[ $(${pkgs.coreutils}/bin/realpath -m "$entry") == "$expected" ]]; then
          ((count += 1))
        fi
      done
      test "$count" = 1
    ' || fail "managed Bash duplicated the existing session bin"
  # Interactive Bash reads the host's /etc/bashrc before eon.bashrc, and
  # macOS builds have no sandbox to hide it. The user's ~/.bashrc, which
  # eon.bashrc sources before its integrations, undoes what a host file
  # may change: PATH, PROMPT_COMMAND, and integrations already set up.
  printf '%s\n' \
    'PATH=$EON_CHECK_PATH' \
    'unset PROMPT_COMMAND' \
    'unset -f starship_precmd __zoxide_hook __atuin_history _carapace_completer _mise_hook' \
    'if [[ ''${EON_CHECK_CUSTOM_PROMPT-} == 1 ]]; then PS1=custom; fi' \
    'eval "''${EON_CHECK_RC-}"' \
    > "$HOME/.bashrc"
  # Runs COMMAND in managed Bash with PATH set to SEARCH_PATH.
  managed_bash() {
    EON_CHECK_PATH=$1 PATH=$1 eon-bash -i -c "$2"
  }
  test "$(${pkgs.coreutils}/bin/readlink -f "$(command -v eon)")" = "$(${pkgs.coreutils}/bin/readlink -f ${eonPackage}/bin/eon)" \
    || fail "eon on the managed PATH is not the package's eon"
  for command in nu bash; do
    version_output=$("$command" --version) || fail "$command --version failed"
    test -n "$version_output" && test "$("eon-$command" --version)" = "$version_output" \
      || fail "eon-$command --version differs from $command --version"
  done
  eon-nu -c 'help clip copy | ignore; help clip paste | ignore' \
    || fail "Nushell lacks clip copy or clip paste"
  test "$(eon-nu --config ${eonPackage}/libexec/eon/shell/nu/0/eon.nu -c 'scope aliases | where name == "clc" | get expansion.0')" = 'clip copy' \
    || fail "Nushell alias clc is not clip copy"
  test "$(eon-nu --config ${eonPackage}/libexec/eon/shell/nu/0/eon.nu -c 'scope aliases | where name == "clp" | get expansion.0')" = 'clip paste' \
    || fail "Nushell alias clp is not clip paste"
  # A scoped overlay leaves directory completion's working directory stale.
  eon-nu --config ${eonPackage}/libexec/eon/shell/nu/15/eon.nu -c '
    use std/assert
    assert equal (overlay list | get name) [zero]
    assert equal $env.STARSHIP_SHELL nu
    assert equal ($env.PROMPT_COMMAND | describe) closure' \
    || fail "Nushell Starship activation changes overlays or loses its prompt"
  managed_bash "$PATH" 'for tool in starship zoxide atuin carapace; do name=_eon_$tool; test -x "''${!name}" || exit 1; done' \
    || fail "managed Bash did not set up Starship, Zoxide, Atuin and Carapace"

  # Exercise shell-owned prompts, including configs created after startup.
  # XDG_CONFIG_HOME deliberately differs: Starship discovers only ~/.config.
  (
    unset STARSHIP_CONFIG
    export XDG_CONFIG_HOME="$TMPDIR/starship-xdg"
    ${pkgs.coreutils}/bin/mkdir -p "$HOME/.config" "$XDG_CONFIG_HOME" "$EON_CONFIG_HOME"
    printf 'format = "from-xdg"\n' > "$XDG_CONFIG_HOME/starship.toml"
    managed_bash "$PATH" 'source ${starshipBashCheck}' \
      || fail "managed Bash lost Starship default or user-config precedence"
    eon-nu --config ${eonPackage}/libexec/eon/shell/nu/1/eon.nu -c 'source ${starshipNuCheck}' \
      || fail "managed Nushell lost Starship default or user-config precedence"

    printf '[shell]\nstarship = false\n' > "$EON_CONFIG_HOME/config.toml"
    managed_bash "$PATH" '! declare -F _eon_starship_prompt >/dev/null' \
      || fail "managed Bash applied its Starship default while disabled"
    eon-nu --config ${eonPackage}/libexec/eon/shell/nu/0/eon.nu -c \
      'if (scope commands | any { $in.name == "_eon_starship_prompt" }) { exit 1 }' \
      || fail "managed Nushell applied its Starship default while disabled"
    ${pkgs.coreutils}/bin/rm "$EON_CONFIG_HOME/config.toml"
    EON_CHECK_CUSTOM_PROMPT=1 managed_bash "$PATH" \
      '[[ $PS1 == custom ]] && ! declare -F _eon_starship_prompt >/dev/null' \
      || fail "managed Bash replaced a custom prompt"
    printf '%s\n' '$env.PROMPT_COMMAND = {|| "custom" }' \
      'source ${eonPackage}/libexec/eon/shell/nu/1/eon.nu' > "$TMPDIR/custom-prompt.nu"
    eon-nu --config "$TMPDIR/custom-prompt.nu" -c \
      'use std/assert; assert equal (do $env.PROMPT_COMMAND) custom' \
      || fail "managed Nushell replaced a custom prompt"
  )
  if ${pkgs.gnugrep}/bin/grep -rl ${builtins.storeDir} ${eonPackage}/libexec/eon/shell; then
    fail "the shell tree names store paths"
  elif test $? != 1; then
    fail "cannot search the shell tree"
  fi

  # Each managed shell activates the host's mise, and starts without it
  # when mise is missing, fails, or [shell] mise is false. Nushell's
  # activation is a pre_prompt string hook; the check evaluates it.
  eon_nu=${eonPackage}/libexec/eon/shell/nu/0/eon.nu
  mise_hooks() {
    eon-nu --config "$eon_nu" -c '$env.config.hooks.pre_prompt? | default [] | length'
  }
  no_mise_hooks=$(mise_hooks) || fail "Nushell cannot load eon.nu"
  managed_bash "$PATH" 'test -z "''${EON_MISE_PROBE-}"' \
    || fail "managed Bash activated mise with none on PATH"
  managed_bash "$PATH:${fakeMise}/bin" 'test "$EON_MISE_PROBE" = bash' \
    || fail "managed Bash did not activate the mise on PATH"
  # The hook is due before activation. Its condition turns false once
  # the hook's own `use mise` defines the command mise, or once a
  # sourced activation defines mise_hook.
  PATH="$PATH:${fakeMise}/bin" eon-nu --config "$eon_nu" -c '
    let hook = $env.config.hooks.pre_prompt | first
    if not (do $hook.condition) { exit 1 }
    $hook.code | save mise-hook.nu' \
    || fail "Nushell's mise hook is not due before activation"
  test "$(PATH="$PATH:${fakeMise}/bin" eon-nu --config "$eon_nu" -c '
    source mise-hook.nu
    if (do ($env.config.hooks.pre_prompt | first | get condition)) { exit 1 }
    print $"($env.EON_MISE_PROBE) ($env.EON_MISE_HOOK)"')" = 'nu ran' \
    || fail "Nushell's mise hook did not activate mise, or stayed due after it"
  PATH="$PATH:${fakeMise}/bin" eon-nu --config "$eon_nu" -c '
    def --env mise_hook [] {}
    if (do ($env.config.hooks.pre_prompt | first | get condition)) { exit 1 }' \
    || fail "Nushell's mise hook stays due after a sourced activation"
  export FAKE_MISE_FAIL=1
  managed_bash "$PATH:${fakeMise}/bin" 'test -z "''${EON_MISE_PROBE-}"' \
    || fail "managed Bash kept a failed mise activation"
  test "$(PATH="$PATH:${fakeMise}/bin" mise_hooks)" = "$no_mise_hooks" \
    || fail "Nushell added a mise hook when mise fails"
  unset FAKE_MISE_FAIL
  ${pkgs.coreutils}/bin/mkdir -p "$EON_CONFIG_HOME"
  printf '[shell]\nmise = false\n' > "$EON_CONFIG_HOME/config.toml"
  managed_bash "$PATH:${fakeMise}/bin" 'test -z "''${EON_MISE_PROBE-}"' \
    || fail "managed Bash activated mise with [shell] mise = false"
  test "$(PATH="$PATH:${fakeMise}/bin" mise_hooks)" = "$no_mise_hooks" \
    || fail "Nushell added a mise hook with [shell] mise = false"
  ${pkgs.coreutils}/bin/rm "$EON_CONFIG_HOME/config.toml"

  # The first Atuin on the host's PATH owns Eon's hooks and the plain command,
  # even behind Eon's own directories. The bundled one is only the fallback.
  tail=${eonPackage}/libexec/eon/atuin-fallback
  # Each character that Bash, the popup's sh or Nushell could read as syntax.
  host=$TMPDIR/$'it\'s a $h`o"s\\t\nbin' later="$TMPDIR/later"
  ${pkgs.coreutils}/bin/mkdir -p "$TMPDIR/directory/atuin" "$TMPDIR/plain" "$host" "$later" "$TMPDIR/cwd"
  : > "$TMPDIR/plain/atuin"
  ${pkgs.coreutils}/bin/cp ${fakeAtuin} "$host/atuin"
  printf '#!${pkgs.runtimeShell}\necho later >> "$HOME/atuin-calls"\n' > "$later/atuin"
  ${pkgs.coreutils}/bin/chmod +x "$later/atuin"
  ${pkgs.coreutils}/bin/cp "$later/atuin" "$TMPDIR/cwd/atuin"
  ${pkgs.coreutils}/bin/ln -s ${eonPackage}/libexec/eon/bin "$TMPDIR/bin-alias"
  ${pkgs.coreutils}/bin/ln -s "$tail" "$TMPDIR/tail-alias"
  skipped="$TMPDIR/missing:$TMPDIR/directory:$TMPDIR/plain:$TMPDIR/bin-alias"
  init_flags='--disable-up-arrow --disable-ai'
  # Fails with MESSAGE unless the fake Atuins ran exactly the EXPECTED calls.
  atuin_calls() {
    local calls=
    if test -e "$HOME/atuin-calls"; then calls=$(< "$HOME/atuin-calls"); fi
    test "$calls" = "$1" || fail "$2: the host Atuin ran: $calls"
    ${pkgs.coreutils}/bin/rm -f "$HOME/atuin-calls"
  }
  # Runs Nushell code after eon.nu for MASK (4 is Atuin, 16 its no-bind form),
  # with a native configuration that sets PATH as ~/.bashrc does above.
  managed_nu() {
    printf '%s\n' '$env.PATH = ($env.EON_CHECK_PATH | split row ":")' \
      "source ${eonPackage}/libexec/eon/shell/nu/$1/eon.nu" > "$TMPDIR/managed.nu"
    EON_CHECK_PATH=$2 PATH=$2 eon-nu --config "$TMPDIR/managed.nu" -c "$3"
  }
  export TAIL=$tail HOST=$host/atuin
  cd "$TMPDIR/cwd"
  # Carapace adds its own directory to PATH.
  printf '[shell]\ncarapace = false\n' > "$EON_CONFIG_HOME/config.toml"

  bash_fallback='
    declare -F __atuin_history >/dev/null && [[ $_eon_atuin -ef $TAIL/atuin ]] || exit 1
    [[ $PATH == "$WANT" && ( $PATH == *::* || $(type -P atuin) -ef $TAIL/atuin ) ]]'
  nu_fallback='
    use std/assert
    assert (($env.config.keybindings | where name == atuin | get 0.event.cmd) =~ "atuin-fallback/atuin")
    assert equal ($env.PATH | str join ":") $env.WANT
    assert ("" in $env.PATH or (which atuin | get 0.path | path expand) == ($env.TAIL | path join atuin | path expand))'
  # An empty entry is the working directory. The plain command may find the
  # Atuin there, but Eon's hooks must not run it.
  for case in "$PATH:$tail|$PATH:$tail" \
    "$PATH:$TMPDIR/tail-alias:$skipped:$tail/|$PATH:$skipped:$tail" \
    "$PATH::$skipped:$tail|$PATH::$skipped:$tail"; do
    export WANT=''${case#*|}
    managed_bash "''${case%%|*}" "$bash_fallback" || fail "managed Bash lost the bundled Atuin: $case"
    managed_nu 4 "''${case%%|*}" "$nu_fallback" || fail "Nushell lost the bundled Atuin: $case"
  done
  atuin_calls "" "no host Atuin"

  for case in "$PATH:$tail:$skipped:$host:$later|$PATH:$skipped:$host:$later:$tail" \
    "$host::$PATH:$TMPDIR/tail-alias:$later|$host::$PATH:$later:$tail" \
    "$PATH:$host|$PATH:$host"; do
    export WANT=''${case#*|}
    for strict in ":" "set -eu"; do
      EON_CHECK_RC=$strict managed_bash "''${case%%|*}" '
        [[ $_eon_atuin == "$HOST" && $EON_ATUIN_PROBE == host && $PATH == "$WANT" ]] || exit 1
        [[ $(type -P atuin) == "$HOST" ]] || exit 1
        ${pkgs.coreutils}/bin/env | ${pkgs.gnugrep}/bin/grep -E "^(EON_|TERMINFO)" \
          | ${pkgs.diffutils}/bin/diff - "$HOME/atuin-env"' \
        || fail "managed Bash did not use the host Atuin after $strict: $case"
      atuin_calls "bind|init bash $init_flags
  bind|uuid" "managed Bash"
    done
    managed_nu 4 "''${case%%|*}" '
      use std/assert
      assert equal ($env.PATH | str join ":") $env.WANT
      assert equal (which atuin | get 0.path) $env.HOST
      $env.config.hooks.pre_prompt | last | get code | save --force ($env.HOME | path join atuin-hook.nu)' \
      || fail "Nushell did not take the host Atuin: $case"
    managed_nu 0 "$PATH" 'source ($nu.home-dir | path join atuin-hook.nu)
      use std/assert
      assert equal $env.EON_ATUIN_PROBE host
      let binding = $env.config.keybindings | where name == atuin | get 0.event.cmd
      assert ($binding | str contains $"run-external ($env.HOST | to nuon) search")' \
      || fail "Nushell's Atuin hook does not use the host Atuin: $case"
    atuin_calls "bind|init nu $init_flags" "Nushell"
  done

  # Bash searches the PATH that ~/.bashrc leaves, exported or not, set or not.
  EON_CHECK_RC='unset PATH; PATH=$EON_CHECK_PATH; set -eu' managed_bash "$PATH:$host" '[[ $_eon_atuin == "$HOST" ]]' \
    || fail "managed Bash did not search a PATH that is not exported"
  atuin_calls "bind|init bash $init_flags
  bind|uuid" "a PATH that is not exported"
  EON_CHECK_RC='unset PATH; set -eu' managed_bash "$PATH:$host" '[[ $_eon_atuin -ef $TAIL/atuin ]]' \
    || fail "managed Bash without a PATH lost the bundled Atuin"
  atuin_calls "" "no PATH"

  # A shell inside a managed shell chooses again from the same PATH.
  WANT="$PATH:$host:$tail" managed_bash "$PATH:$tail:$host" 'EON_CHECK_PATH=$PATH eon-bash -i -c \
    "[[ \$_eon_atuin == \"\$HOST\" && \$PATH == \"\$WANT\" ]]"' || fail "a nested Bash changed Atuin or PATH"
  atuin_calls "bind|init bash $init_flags
  bind|uuid
  bind|init bash $init_flags" "nested Bash"

  # Atuin's tmux popup hands `sh` a command string, so both paths are quoted.
  tools=${pkgs.lib.makeBinPath [ pkgs.coreutils pkgs.gnused pkgs.bash ]}
  managed_bash "$PATH:$host:$tools" '
    tmux() { while [[ $1 != -- ]]; do shift; done; "''${@:2}"; }
    __atuin_tmux_popup_check() { :; }
    READLINE_LINE="it'"'"'s" __atuin_search_cmd "two words"
    [[ $(< "$HOME/atuin-search-path") == "$PATH" ]]' \
    || fail "Atuin's tmux popup lost the host Atuin or PATH"
  atuin_calls "bind|init bash $init_flags
  bind|uuid
  bind|search two words -i" "the tmux popup"

  # ATUIN_NOBIND counts even when empty, and drops the key binding alone.
  ATUIN_NOBIND= managed_bash "$PATH:$host" '[[ $__atuin_bind_ctrl_r == false ]]' \
    || fail "managed Bash bound the host Atuin's keys with ATUIN_NOBIND set"
  managed_nu 20 "$PATH:$host" '
    if ($env.config.hooks.pre_prompt | last | get code) =~ "keycode: char_r" { exit 1 }' \
    || fail "Nushell bound the host Atuin's keys in its no-bind form"
  atuin_calls "1|init bash $init_flags
  |uuid
  1|init nu $init_flags" "no-bind shells"

  # An existing integration and [shell] atuin = false leave the host Atuin alone.
  EON_CHECK_RC='__atuin_history() { :; }' managed_bash "$PATH:$host" 'test -z "''${_eon_atuin-}"' \
    || fail "managed Bash replaced an existing Atuin integration"
  printf '[shell]\natuin = false\n' > "$EON_CONFIG_HOME/config.toml"
  managed_bash "$PATH:$tail:$host" \
    '! declare -F __atuin_history >/dev/null && [[ $(type -P atuin) == "$HOST" ]]' \
    || fail "managed Bash activated Atuin with [shell] atuin = false"
  ${pkgs.coreutils}/bin/rm "$EON_CONFIG_HOME/config.toml"
  managed_nu 0 "$PATH:$tail:$host" 'if (which atuin | get 0.path) != $env.HOST { exit 1 }' \
    || fail "Nushell without Atuin's integration hides the host Atuin"
  atuin_calls "" "disabled Atuin"

  # A host Atuin that fails is reported and never replaced by the bundled one.
  for case in "fail|init failed (exit status: 1) broken" "empty|Eon does not support this init script" \
    "binary|invalid utf-8" "large|init printed more than 1 MiB" "hang|init did not finish within 1 second" \
    "slow|init did not finish within 1 second"; do
    export FAKE_ATUIN=''${case%%|*}
    mode=$FAKE_ATUIN error="eon: cannot initialize Atuin: $HOST: ''${case#*|}"
    managed_bash "$PATH:$tail:$host" '
      ! declare -F __atuin_history >/dev/null && declare -F __zoxide_hook >/dev/null' 2> "$TMPDIR/atuin.log" \
      || fail "managed Bash did not start after the host Atuin's init: $mode"
    managed_nu 4 "$PATH:$tail:$host" 'if "atuin" in $env.config.keybindings.name { exit 1 }' 2>> "$TMPDIR/atuin.log" \
      || fail "Nushell did not start after the host Atuin's init: $mode"
    log=$(< "$TMPDIR/atuin.log")
    [[ $log == *"$error"*"$error"* && $log != *"$error"*"$error"*"$error"* ]] \
      || fail "each shell must report a failed host Atuin once: $mode: $log"
    # Two slow runs share one second. A loaded machine may cut the first, so nothing counts them.
    if [[ $mode == slow ]]; then ${pkgs.coreutils}/bin/rm -f "$HOME/atuin-calls"; continue; fi
    atuin_calls "bind|init bash $init_flags
  bind|init nu $init_flags" "a host Atuin that breaks with $mode"
  done
  export FAKE_ATUIN=old
  managed_bash "$PATH:$host" '[[ $_eon_atuin == "$HOST" && $EON_ATUIN_PROBE == host ]]' \
    || fail "managed Bash did not use a host Atuin without --disable-ai"
  managed_nu 4 "$PATH:$host" '
    if ($env.config.hooks.pre_prompt | last | get code) !~ "EON_ATUIN_PROBE" { exit 1 }' \
    || fail "Nushell did not use a host Atuin without --disable-ai"
  atuin_calls "bind|init bash $init_flags
  bind|init bash --disable-up-arrow
  bind|uuid
  bind|init nu $init_flags
  bind|init nu --disable-up-arrow" "a host Atuin without --disable-ai"
  unset FAKE_ATUIN
  cd "$TMPDIR"
  ${pkgs.lib.optionalString pkgs.stdenv.isLinux ''
    ${shellPromptCheck} ${eonPackage} ${pkgs.util-linux}/bin/script \
      ${pkgs.bash-preexec}/share/bash/bash-preexec.sh ${pkgs.blesh}/share/blesh/ble.sh \
      ${pkgs.lib.makeBinPath [ pkgs.coreutils pkgs.gnused pkgs.gnugrep pkgs.gawk pkgs.ncurses pkgs.procps pkgs.bashInteractive ]} \
      ${pkgs.bash}/bin/bash ${proxyAtuin}/bin

    # Eon's Helix is built without Steel (EON-C9): hx runs no init.scm, from a
    # repository's .helix or from Eon's Helix directory. Helix needs a
    # terminal, which script gives it. A Steel build runs init.scm before
    # its first frame, so the check waits until Helix has drawn the file's
    # name.
    ${pkgs.coreutils}/bin/mkdir -p "$TMPDIR/repo/.helix" "$EON_CONFIG_HOME/helix"
    : > "$TMPDIR/repo/.helix/helix.scm"
    : > "$EON_CONFIG_HOME/helix/helix.scm"
    printf '(create-directory! "%s")\n' "$TMPDIR/repo-steel" > "$TMPDIR/repo/.helix/init.scm"
    printf '(create-directory! "%s")\n' "$TMPDIR/user-steel" > "$EON_CONFIG_HOME/helix/init.scm"
    (cd "$TMPDIR/repo" && TERM=xterm-256color exec ${pkgs.util-linux}/bin/script -qec 'hx notes.txt' /dev/null) \
      < /dev/null > "$TMPDIR/helix.log" 2>&1 &
    helix=$!
    drawn=
    for _ in $(${pkgs.coreutils}/bin/seq 600); do
      if ${pkgs.gnugrep}/bin/grep -aq 'notes\.txt' "$TMPDIR/helix.log"; then
        drawn=1
        break
      fi
      ${pkgs.coreutils}/bin/sleep 0.1
    done
    kill "$helix" 2> /dev/null || true
    wait "$helix" || true
    if test -z "$drawn" || test -e "$TMPDIR/repo-steel" || test -e "$TMPDIR/user-steel"; then
      ${pkgs.coreutils}/bin/tail -c 4096 "$TMPDIR/helix.log" | ${pkgs.coreutils}/bin/cat -v >&2
      test -n "$drawn" || fail "Helix did not draw notes.txt"
      test ! -e "$TMPDIR/repo-steel" \
        || fail "Helix ran the repository's .helix/init.scm"
      fail "Helix ran init.scm from Eon's Helix directory"
    fi
  ''}
  ${pkgs.coreutils}/bin/touch "$out"
''
