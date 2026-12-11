{ pkgs, helix, helixPackage, helixFullPackage, eonPackage, defaultGrammars }:
let
  inherit (pkgs) lib;
  languages = (builtins.fromTOML (builtins.readFile "${helix}/languages.toml")).language;
  grammar = language: language.grammar or language.name;
  probes = builtins.filter (language:
    builtins.elem (grammar language) defaultGrammars
    && builtins.pathExists "${helix}/runtime/queries/${language.name}/highlights.scm"
  ) languages;
  ext = pkgs.stdenv.hostPlatform.extensions.sharedLibrary;
in
assert lib.assertMsg (builtins.all (id: builtins.elem id (map grammar probes)) defaultGrammars)
  "Every curated Helix grammar needs a language with highlight queries";
pkgs.runCommand "eon-helix-runtime-grammars" { } ''
  set -euo pipefail
  shopt -s nullglob dotglob
  export HOME="$TMPDIR/home" XDG_CONFIG_HOME="$TMPDIR/config" XDG_DATA_HOME="$TMPDIR/data"
  export XDG_CACHE_HOME="$TMPDIR/cache" XDG_STATE_HOME="$TMPDIR/state" XDG_RUNTIME_DIR="$TMPDIR/xdg-run"
  export EON_CONFIG_HOME="$TMPDIR/eon" EON_RUNTIME_DIR="$TMPDIR/eon-run" NO_COLOR=1
  unset CARGO_MANIFEST_DIR HELIX_RUNTIME
  mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR" "$EON_RUNTIME_DIR" "$TMPDIR/work"
  cd "$TMPDIR/work"
  managed=${eonPackage}/libexec/eon/bin/hx
  full=${helixFullPackage}/bin/hx
  overlay="$EON_CONFIG_HOME/helix/runtime/grammars"
  exposed=${helixFullPackage}/share/helix/runtime/grammars
  fail() { echo "$*" >&2; exit 1; }
  runtimes() { "$1" --health | sed -n 's/^Runtime directories: //p'; }
  health() {
    local report
    report=$("$1" --health "$2")
    if ! grep -Fxq "Tree-sitter parser: $3" <<< "$report" ||
       { [ "$3" = ✓ ] && ! grep -Fxq 'Highlight queries: ✓' <<< "$report"; }; then
      printf '%s\n' "$report" >&2
      fail "$1: $2 expected parser $3 and highlight queries when present"
    fi
  }
  curatedHealth() {
    for language in ${lib.escapeShellArgs (map (language: language.name) probes)}; do
      health "$managed" "$language" ✓
    done
  }

  dirs=$(runtimes "$managed")
  IFS=';' read -r userRuntime bundled fallback <<< "$dirs"
  [ "$dirs" = "''${overlay%/grammars};$bundled;${helixPackage}/bin/runtime" ] &&
    [ "$bundled" = ${helixPackage.HELIX_DEFAULT_RUNTIME} ] && [ ! -e "$fallback" ] ||
    fail "unexpected managed runtime search path: $dirs"
  printf '%s\n' ${lib.escapeShellArgs defaultGrammars} | sort > expected
  for parser in "$bundled/grammars/"*; do
    [ -f "$parser" ] && [[ "$parser" == *${ext} ]] || fail "unexpected parser file: $parser"
    basename "$parser" ${ext}
  done | sort > actual
  diff -u --label 'expected curated parsers' --label 'bundled parsers' expected actual ||
    fail 'bundled grammar set differs (missing or extra parsers)'

  curatedHealth
  mkdir -p "$overlay"
  for language in verilog systemverilog; do
    health "$managed" "$language" None
    health "$full" "$language" ✓
    ln -s "$exposed/$language${ext}" "$overlay/"
  done
  IFS=';' read -r _ fullRuntime _ <<< "$(runtimes "$full")"
  [ "$exposed" -ef "$fullRuntime/grammars" ] || fail 'full package links the wrong grammar farm'
  curatedHealth
  for language in verilog systemverilog; do health "$managed" "$language" ✓; done
  for language in verilog systemverilog; do
    rm "$overlay/$language${ext}"
    health "$managed" "$language" None
  done
  touch "$out"
''
