{
  description = "Eon";

  nixConfig = {
    extra-substituters = [ "https://eon-yazelix.cachix.org" ];
    extra-trusted-public-keys = [
      "eon-yazelix.cachix.org-1:kPIp7u0Gjoz0GNzmRqeaqs798vU2raSOUpK+3xi7oK0="
    ];
  };

  inputs = {
    # R9 exercises the unmodified pre-reservation cleaner.
    r9-baseline = {
      url = "github:Yazelix/eon/8dde993e5953468ee19fc57fb907ed228acc5959";
      flake = false;
    };
    nixpkgs.url = "github:NixOS/nixpkgs/567a49d1913ce81ac6e9582e3553dd90a955875f";
    crane.url = "github:ipetkov/crane/79fd63528501446749c09f08cad486a58c7d173e";
    rust-overlay = {
      url = "github:oxalica/rust-overlay/52db20539ec0ba063479d66092992d9efcf456ff";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    anima = {
      url = "github:Yazelix/anima/aa93bf16474f2e6692fdf96a82f6664fa03a18e6";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.kinestra.follows = "kinestra";
    };
    helix = {
      url = "github:Yazelix/nova-helix/fd4b0ec8bac395c387611af0d30f26f733865abd";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    yazi = {
      url = "github:sxyazi/yazi/80a63dd5dda6cf69170129dc92aff8f5b2b6401a";
      flake = false;
    };
    ratconfig = {
      url = "github:luccahuguet/ratconfig/e6ec2ebfe84b2358186410680cbcaf0564eb59a2";
      flake = false;
    };
    # Ghostty >= 8c425a7bd needs Zig 0.17, which only this newer nixpkgs
    # carries. This pin supplies Orbit's Zig and check-time Lean 4 for
    # the orbit-laws BendTT kernel (eon-a9tr.1, eon-lxari).
    nixpkgs-zig.url = "github:NixOS/nixpkgs/02c087f3fe673c9e317f206a627cb6b910336dbe";
    ghostty = {
      url = "github:ghostty-org/ghostty/573c4a21e02311ae87844af26b6a7a179f82858e";
      flake = false;
    };
    # Orbit's build-time Bend compiler (orbit/build.rs).
    bend = {
      url = "github:bendlang/bend/624dd9f4607cd29b0871a9b96d413bfb11e92f52";
      flake = false;
    };
    kinestra = {
      url = "github:Yazelix/kinestra/d1589705677dc001304584150557e67cef67f580";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      r9-baseline,
      nixpkgs,
      nixpkgs-zig,
      rust-overlay,
      crane,
      anima,
      helix,
      yazi,
      ratconfig,
      ghostty,
      bend,
      kinestra,
    }:
    let
      inherit (nixpkgs) lib;
      manifest = builtins.fromJSON (builtins.readFile ./components/eon-v5.json);
      # Each target the manifest names gets its outputs from this one definition.
      perSystem =
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          r9CompatFilter = "test(=supervisor::update::handoff::tests::recovery_stop::reservation_survives_owner_exit_and_releases_on_cli_death)";
          r9ProductFilter = "not (${r9CompatFilter})";
          rustToolchain = pkgs.rust-bin.stable."1.100.0".default;
          darwinRustTarget = "aarch64-apple-darwin";
          devRustToolchain =
            if system == "x86_64-linux" then
              rustToolchain.override { targets = [ darwinRustTarget ]; }
            else
              rustToolchain;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = rustToolchain;
            rustc = rustToolchain;
          };
          craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
          zig = nixpkgs-zig.legacyPackages.${system}.zig_0_17;
          eonCargo = builtins.fromTOML (builtins.readFile ./eon/crates/eon/Cargo.toml);
          helixCargo = builtins.fromTOML (builtins.readFile "${helix}/Cargo.toml");
          yaziCargo = builtins.fromTOML (builtins.readFile "${yazi}/Cargo.toml");
          component =
            id:
            let
              matches = builtins.filter (candidate: candidate.id == id) manifest.components;
            in
            if builtins.length matches == 1 && builtins.elem system (builtins.head matches).targets then
              builtins.head matches
            else
              throw "Eon manifest must contain exactly one ${id} component for ${system}";
          orbitIdentity = component "orbit";
          venusIdentity = component "venus";
          # eon-manifest validates the graph. Each in-tree component's path must
          # hold the Cargo package Nix builds for it, at the declared version.
          workspacePackages = {
            orbit = "eon-orbit";
            venus = "eon-venus";
            eon-runtime = "eon-runtime";
            eon-workspace-protocol = "eon-workspace-protocol";
          };
          workspaceVersions = builtins.all (
            identity:
            identity.source.kind != "workspace"
            || (
              let
                cargo = (builtins.fromTOML (builtins.readFile ./${identity.source.path}/Cargo.toml)).package;
              in
              lib.assertMsg (
                cargo.name == workspacePackages.${identity.id} && cargo.version == identity.version
              ) "${identity.id} manifest path or version does not match its Cargo package"
            )
          ) manifest.components;
          # Cargo needs only the crates to build Orbit and Venus. Eon also compiles
          # in the graph and its agent skill, and digests its Nix recipes into its
          # generation identity.
          crateFiles = lib.fileset.difference (lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./orbit
            ./venus
            ./runtime
            ./eon
          ]) (lib.fileset.unions ([
            ./orbit/docs
            ./orbit/LAWS.bend
            ./orbit/PROOF.bend
            ./orbit/proof
            ./venus/docs
          ] ++ map (lib.fileset.fileFilter (file: file.hasExt "md")) [
            ./orbit
            ./venus
            ./runtime
            ./eon
          ]));
          crateSource = lib.fileset.toSource {
            root = ./.;
            fileset = crateFiles;
          };
          workspace = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace;
          workspaceMemberPaths = map (member: ./. + "/${member}") workspace.members;
          # Standalone tools do not contribute to the root workspace's dependency graph.
          dependencySource = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions ([ ./Cargo.toml ./Cargo.lock ] ++ workspaceMemberPaths);
          };
          workspaceManifests = map (path: toString (path + "/Cargo.toml")) ([ ./. ] ++ workspaceMemberPaths);
          checkedDependencySource =
            assert lib.assertMsg (lib.sort builtins.lessThan (craneLib.findCargoFiles dependencySource).cargoTomls == lib.sort builtins.lessThan workspaceManifests)
              "dependency cache source must contain exactly the root workspace manifests";
            dependencySource;
          # Preserve the workspace graph, replacing only selected crates with real files.
          packageSource =
            paths:
            if pkgs.stdenv.isLinux then
              let
                dependencyTables =
                  cargo:
                  map (kind: cargo.${kind} or { }) [
                    "dependencies"
                    "build-dependencies"
                    "dev-dependencies"
                  ];
                pathDependencies =
                  path:
                  let
                    cargo = builtins.fromTOML (builtins.readFile (path + "/Cargo.toml"));
                    tables =
                      dependencyTables cargo
                      ++ lib.concatMap dependencyTables (builtins.attrValues (cargo.target or { }));
                  in
                  lib.concatMap (
                    dependencies:
                    lib.concatLists (
                      lib.mapAttrsToList (
                        name: dependency:
                        let
                          inherited = builtins.isAttrs dependency && (dependency.workspace or false);
                          value = if inherited then workspace.dependencies.${name} else dependency;
                          root = if inherited then ./. else path;
                        in
                        lib.optional (builtins.isAttrs value && value ? path) (root + "/${value.path}")
                      ) dependencies
                    )
                  ) tables;
                required = builtins.genericClosure {
                  startSet = map (path: { key = path; }) paths;
                  operator = entry: map (path: { key = path; }) (pathDependencies entry.key);
                };
                missing = builtins.filter (entry: !(builtins.elem entry.key paths)) required;
                # An unused parent can contain a selected crate; remove only nested members.
                unused = builtins.filter (
                  path:
                  !(builtins.elem path paths)
                  && lib.any (selected: lib.hasPrefix "${toString selected}/" (toString path)) paths
                ) workspaceMemberPaths;
                realSource = lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.difference (lib.fileset.intersection crateFiles (
                    lib.fileset.unions (
                      [
                        ./Cargo.toml
                        ./Cargo.lock
                      ]
                      ++ paths
                    )
                  )) (lib.fileset.unions unused);
                };
                source = craneLib.mkDummySrc {
                  src = checkedDependencySource;
                  extraDummyScript = ''
                    chmod -R u+w "$out"
                    cp -R ${realSource}/. "$out"
                  '';
                };
              in
              assert lib.assertMsg (missing == [ ])
                "packageSource omits path dependencies: ${
                  lib.concatMapStringsSep ", " (entry: toString entry.key) missing
                }";
              assert lib.assertMsg (source.name == "source") "packageSource must unpack to /build/source";
              source
            else
              crateSource;
          # Generation identity digests every component, so Eon retains the full source set.
          workspaceSource = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions ([
              crateFiles
              ./LICENSE
              ./flake.nix
              ./flake.lock
              ./components
              ./.github/ISSUE_TEMPLATE/bug_report.yml
              ./docs/CONFIGURATION.md
              ./docs/USAGE.md
              ./venus/docs/INTERACTION.md
              ./eon/skills/eon/SKILL.md
              ./nix/helix-default-grammars.json
              ./nix/shell-environment.nix
              ./nix/macos-app.nix
              ./nix/yazi-dds-directory.patch
              ./nix/yazi-preview-folder-lock.patch
              ./launcher
            ]
            # Darwin's eonRust check runs nextest, which reads its test groups here.
            ++ lib.optional pkgs.stdenv.isDarwin ./.config/nextest.toml
            # Linux build identity tracks the Vulkan driver slice (docs/CONTRACTS.md EON-C15/EON-C23).
            ++ lib.optional pkgs.stdenv.isLinux ./nix/venus-vulkan-drivers.nix);
          };
          workspaceCargoLock = {
            lockFile = ./Cargo.lock;
            outputHashes."dpi-0.1.1" = "sha256-7+82tPfavc0perCS5w5R2Q/iKNEeG8n0Y50MCpHVDko=";
            outputHashes."libghostty-vt-0.2.1" = "sha256-Wl/JOS2KD/s+fiUz5W2bgXt07gLhwWO9MkPWik/9/gs=";
            outputHashes."rune-0.0.1" = "sha256-Mb7aqbnfdNDXxpR7NiGxlE/dnS5vvFLIv+ywM0qjCtY=";
          };
          r9Baseline = rustPlatform.buildRustPackage {
            pname = "eon-r9-baseline";
            inherit ((builtins.fromTOML (builtins.readFile "${r9-baseline}/eon/crates/eon/Cargo.toml")).package) version;
            src = r9-baseline;
            cargoLock = {
              lockFile = "${r9-baseline}/Cargo.lock";
              # Fixed with the historical lock, independently of the product's pins.
              outputHashes."dpi-0.1.1" = "sha256-5PryoOJXKGW/5cGtDynPnyTwk5kZg5azgeDbYSj0Q9k=";
              outputHashes."libghostty-vt-0.2.1" = "sha256-Wl/JOS2KD/s+fiUz5W2bgXt07gLhwWO9MkPWik/9/gs=";
              outputHashes."rune-0.0.1" = "sha256-6Vx7hGY/3MpGj8U4JGXVw1jOKhM6dMqSyni+Gq3Dlpc=";
            };
            cargoBuildFlags = [ "--locked" "-p" "eon" "--bin" "eon" ];
            strictDeps = true;
            doCheck = false;
          };
          r9BaselineCli = "${r9Baseline}/bin/eon";
          venusRuneGraphCheck = let
            winitPatch = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).patch.crates-io.winit;
            winitSource = "${winitPatch.git}?rev=${winitPatch.rev}#${builtins.substring 0 8 winitPatch.rev}";
          in pkgs.stdenvNoCC.mkDerivation {
            name = "eon-venus-rune-graph";
            src = crateSource;
            cargoDeps = rustPlatform.importCargoLock workspaceCargoLock;
            nativeBuildInputs = [ rustToolchain rustPlatform.cargoSetupHook ];
            dontBuild = true;
            installPhase = ''
              if ! cargo tree --locked --offline --target ${pkgs.stdenv.hostPlatform.rust.rustcTarget} \
                -p ${workspacePackages.venus} --edges normal,build \
                --prefix none --format '{p}|{f}|' > venus-rune-graph; then
                echo "venus-rune-graph: could not resolve the locked dependency graph" >&2
                exit 1
              fi
              awk -F '[|]' -v linux=${lib.boolToString pkgs.stdenv.isLinux} \
                -v winitSource=${lib.escapeShellArg winitSource} '
                {
                  split($1, identity, " ")
                  package = identity[1]
                  if (package ~ /^(x11|x11-dl|x11rb|x11rb-protocol|as-raw-xcb-connection|xcb|xkbcommon-x11|sctk-adwaita|accesskit_winit)$/ ||
                      (linux == "true" && package == "arboard")) {
                    print "venus-rune-graph: forbidden dependency " package > "/dev/stderr"
                    failed = 1
                  }
                  if ((package == "winit" || package == "dpi") && !seen[$1]++) {
                    sources[package]++
                    if (index($1, "(" winitSource ")") == 0) {
                      print "venus-rune-graph: expected root-patched " package ", found " $1 > "/dev/stderr"
                      failed = 1
                    }
                  }
                  if (package == "rune" && !seen[$1]++) sources[package]++
                  if (package ~ /^rune(-|$)/ || package == "winit") {
                    excludedDefaults = package ~ /^rune(-(gpu|image|media|spell|text))?$/
                    count = split($2, features, ",")
                    for (i = 1; i <= count; i++) {
                      if (features[i] == "x11" || (excludedDefaults && features[i] == "default") ||
                          (package == "winit" && features[i] ~ /^wayland-csd-adwaita/)) {
                        print "venus-rune-graph: forbidden feature " package "/" features[i] > "/dev/stderr"
                        failed = 1
                      }
                    }
                  }
                }
                END {
                  if (sources["rune"] != 1 || sources["winit"] != 1 || sources["dpi"] != 1) {
                    print "venus-rune-graph: expected one identity each for Rune, winit and dpi" > "/dev/stderr"
                    failed = 1
                  }
                  exit failed
                }
              ' venus-rune-graph
              touch "$out"
            '';
          };
          codexbarIdentity = component "codexbar";
          animaIdentity = component "anima";
          nushellIdentity = component "nushell";
          bashIdentity = component "bash";
          starshipIdentity = component "starship";
          zoxideIdentity = component "zoxide";
          fzfIdentity = component "fzf";
          atuinIdentity = component "atuin";
          carapaceIdentity = component "carapace";
          helixIdentity = component "helix";
          yaziIdentity = component "yazi";
          lazygitIdentity = component "lazygit";
          ratconfigIdentity = component "ratconfig";
          animaPackage = anima.packages.${system}.anima;

          githubSource =
            identity: hash:
            let
              match = builtins.match "https://github.com/([^/]+)/([^/]+)\\.git" identity.source.url;
            in
            assert identity.source.kind == "git";
            assert match != null;
            pkgs.fetchFromGitHub {
              owner = builtins.elemAt match 0;
              repo = builtins.elemAt match 1;
              rev = identity.revision;
              inherit hash;
            };
          # Each wrapper environment has one definition. makeWrapper renders it here, and
          # nix/bundle-relink.nix renders the same attrset into the bundle launcher's table.
          wrapperArgs =
            {
              set ? { },
              setDefault ? { },
              prefix ? { },
              unset ? [ ],
            }:
            lib.escapeShellArgs (
              lib.concatLists (
                lib.mapAttrsToList (name: value: [ "--set" name value ]) set
                ++ lib.mapAttrsToList (name: value: [ "--set-default" name value ]) setDefault
                ++ lib.mapAttrsToList (name: paths: [ "--prefix" name ":" (lib.concatStringsSep ":" paths) ]) prefix
                ++ map (name: [ "--unset" name ]) unset
              )
            );
          managedPackage =
            identity: package:
            assert package.version == identity.version;
            package.overrideAttrs (_: {
              src = githubSource identity package.src.outputHash;
            });

          codexbarEnvironment.setDefault = {
            SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
            CURL_CA_BUNDLE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
          };
          codexbarPackage =
            assert codexbarIdentity.revision == "7c08c0ae783b72040b728757eb85a6cfe4fc2443";
            pkgs.stdenvNoCC.mkDerivation {
              pname = "codexbar";
              inherit (codexbarIdentity) version;
              # Both archives come from the same release with the same layout.
              src = pkgs.fetchurl {
                x86_64-linux = {
                  url = "https://github.com/steipete/CodexBar/releases/download/v${codexbarIdentity.version}/CodexBarCLI-v${codexbarIdentity.version}-linux-musl-x86_64.tar.gz";
                  hash = "sha256-oC26jOydDYucyteY5LxuonAbfIAcud1z9vzf7b5QfcY=";
                };
                aarch64-darwin = {
                  url = "https://github.com/steipete/CodexBar/releases/download/v${codexbarIdentity.version}/CodexBarCLI-v${codexbarIdentity.version}-macos-arm64.tar.gz";
                  hash = "sha256-nblQWO3ciCQdIoUVowr2hoygZ7qaJkUuRkLvWeL1T1I=";
                };
              }.${system};
              sourceRoot = ".";
              nativeBuildInputs = [ pkgs.makeWrapper ];
              dontBuild = true;
              dontStrip = true;
              installPhase = ''
                runHook preInstall
                test "$(cat VERSION)" = "$version"
                mkdir -p "$out/bin"
                cp CodexBarCLI VERSION "$out/bin/"
              '' + lib.optionalString pkgs.stdenv.isLinux ''
                # Eon only runs `usage --provider codex|claude --source cli|oauth --format json --json-only`
                # and nobody debugs CodexBar's own crashes, so DWARF and its symbol table buy nothing.
                ${lib.getExe' pkgs.binutils "strip"} --strip-all "$out/bin/CodexBarCLI"
              '' + ''
                cp -R CodexBar_CodexBarCore.bundle "$out/bin/"
                install -Dm444 ${./licenses/codexbar-MIT} "$out/share/licenses/codexbar/LICENSE"
                wrapProgram "$out/bin/CodexBarCLI" ${wrapperArgs codexbarEnvironment}
                "$out/bin/CodexBarCLI" --version | grep -F "$version"
                runHook postInstall
              '';
              meta = { license = lib.licenses.mit; platforms = [ system ]; };
            };

          # Upstream's library-only list includes lazy transitive packages too.
          ghosttyDeps = pkgs.runCommand "ghostty-zig-system-deps" {
            nativeBuildInputs = [ zig pkgs.cacert ];
            outputHashMode = "recursive";
            outputHashAlgo = "sha256";
            outputHash = "sha256-esU273Hc2wlU9qZZPk7xa1DGFpw0pPJDCkLGS5SolwY=";
          } ''
            export ZIG_GLOBAL_CACHE_DIR="$TMPDIR/zig-cache"
            sh ${ghostty}/nix/build-support/fetch-zig-cache.sh ${ghostty}/deps/libghostty-vt.txt
            mv "$ZIG_GLOBAL_CACHE_DIR/p" "$out"
          '';
          # Prebuilt static libghostty-vt archive from the pinned Ghostty source
          # and Zig deps; shared by the dev shell and Nix package builds via pkg-config.
          libghosttyVt =
            assert ghostty.rev == "573c4a21e02311ae87844af26b6a7a179f82858e";
            pkgs.stdenv.mkDerivation {
              pname = "libghostty-vt";
              version = "1.0.2-${builtins.substring 0 8 ghostty.rev}"; # Ghostty vt-1.0.2 pin
              src = ghostty;
              nativeBuildInputs = [
                zig.hook
              ]
              # Ghostty runs Apple's libtool and xcrun nmedit, absent from Darwin stdenv.
              ++ lib.optionals pkgs.stdenv.hostPlatform.isDarwin [ pkgs.cctools ];
              dontSetZigDefaultFlags = true;
              dontUseZigBuild = true;
              dontUseZigCheck = true;
              dontStrip = true;
              # Dev shell and eon-test deliberately use the shipped ReleaseFast build
              # rather than a second Debug archive. Native builds omit -Dtarget like
              # libghostty-vt-sys/build.rs; Ghostty's Config.zig pins macOS min 13.0.0.
              zigBuildFlags = [
                "-Demit-lib-vt=true"
                "-Doptimize=ReleaseFast"
                "-Dcpu=baseline"
                "-Demit-xcframework=false"
                "-Dapp-runtime=none"
                "--system"
                "${ghosttyDeps}"
              ];
              postInstall = ''
                rm -rf "$out/lib/cmake" "$out/lib"/libghostty-vt.so* "$out/lib"/libghostty-vt*.dylib "$out/lib/pkgconfig/libghostty-vt.pc"
                test -f "$out/lib/libghostty-vt.a"
                test -f "$out/lib/pkgconfig/libghostty-vt-static.pc"
                test -f "$out/include/ghostty/vt.h"
              '';
            };

          # orbit/build.rs runs the pinned Bend compiler with this bun and compiles its C
          # with this clang, named rather than read from PATH so clang never becomes the dev
          # shell's cc and both are keyed build inputs. Without BEND_NO_TELEMETRY the
          # compiler contacts bend-lang.com once a day and writes ~/.bend. Orbit's package
          # and the dev shell share this.
          bendBuildEnv = {
            BEND_SOURCE_DIR = bend;
            BEND_BUN = "${pkgs.bun}/bin/bun";
            BEND_CLANG = "${pkgs.clang}/bin/clang";
            BEND_NO_TELEMETRY = "1";
          };
          # macOS's system ncurses reads only the legacy terminfo format, whose
          # numbers stop at 0x7fff, under hex directory names, so Darwin's entry
          # caps xterm-256color's pairs#0x10000 and adds 65 -> e, as kitty's does
          # (ORB-C10). orbit-terminfo-darwin inspects it on Linux.
          darwinTerminfo =
            let
              source = builtins.readFile ./orbit/terminfo/eon-darwin.terminfo;
              parent = "use=xterm-256color,";
              capped = builtins.replaceStrings [ parent ] [ "pairs#0x7fff, ${parent}" ] source;
            in
            assert lib.hasInfix parent source;
            pkgs.runCommand "eon-terminfo-darwin" { } ''
              ${pkgs.ncurses}/bin/tic -x -o terminfo ${builtins.toFile "eon.terminfo" capped}
              install -Dm444 terminfo/*/eon "$out/share/terminfo/e/eon"
              ln -s e "$out/share/terminfo/65"
            '';
          # nixpkgs copies vendors without preserving mtimes; build scripts otherwise
          # see newer sources than crane's restored artifacts and rebuild dependencies.
          cargoVendorTimestamps = ''
            find "$cargoDepsCopy" -exec touch -h -d @1 {} +
          '';
          # Cache each package's existing feature selection, including test dependencies.
          # One --workspace build would unify different features and miss these artifacts.
          workspaceCargoArtifacts = craneLib.buildDepsOnly {
            pname = "eon-workspace";
            version = "0";
            src = checkedDependencySource;
            cargoVendorDir = null;
            cargoDeps = rustPlatform.importCargoLock workspaceCargoLock;
            postPatch = cargoVendorTimestamps;
            installCargoArtifactsMode = "use-symlink";
            # buildRustPackage installs every top-level executable, including cached dummies.
            preInstall = ''
              find target/${pkgs.stdenv.hostPlatform.rust.cargoShortTarget}/release -maxdepth 1 -type f -executable -delete
            '';
            strictDeps = true;
            doIncludeCrossToolchainEnv = false;
            nativeBuildInputs = [
              rustPlatform.cargoSetupHook
              rustPlatform.cargoBuildHook
              rustPlatform.cargoCheckHook
              (pkgs.cargo-auditable-cargo-wrapper.override { cargo = rustToolchain; })
              pkgs.pkg-config
            ];
            buildInputs = venusBuildInputs ++ [ libghosttyVt ];
            cargoBuildType = "release";
            cargoCheckType = "release";
            buildPhaseCargoCommand = ''
              for package in ${workspacePackages.orbit} ${workspacePackages.venus} eon eon-bench; do
                cargoBuildFlags=(--package "$package")
                cargoBuildHook
              done
              checkFlags=()
              cargoTestFlags=(--package ${workspacePackages.orbit} --lib --no-run)
              cargoCheckHook
              checkFlags=()
              cargoTestFlags=(--package ${workspacePackages.venus} --no-run)
              cargoCheckHook
            '';
            doCheck = false;
          };
          # Eon's build identity hashes source files; crane's scratch list belongs outside them.
          inheritCargoArtifactsHook = craneLib.inheritCargoArtifactsHook.overrideAttrs (old: {
            buildCommand = old.buildCommand + ''
              substituteInPlace "$out/nix-support/setup-hook" \
                --replace-fail 'mktemp linkCandidatesXXXX.txt' 'mktemp -t linkCandidatesXXXX.txt'
            '';
          });
          cargoArtifactInputs = [ inheritCargoArtifactsHook pkgs.rsync pkgs.zstd ];
          # Snapshot only installable files before tests; build trees are never installed.
          cargoInstallHook = rustPlatform.cargoInstallHook.overrideAttrs (old: {
            buildCommand = old.buildCommand + ''
              substituteInPlace "$out/nix-support/setup-hook" \
                --replace-fail 'cp -r ''${releaseDir}/* $tmpDir/' \
                'find "$releaseDir" -mindepth 1 -maxdepth 1 ! -type d -exec cp -P -t "$tmpDir" {} +'
            '';
          });
          # Cargo freshness misses package-local third-party inputs; put these in workspaceCargoArtifacts:
          # pkg-config -sys libraries, undeclared build-script environment, and vendor patches.
          buildWorkspacePackage =
            args:
            (rustPlatform.buildRustPackage.override { inherit cargoInstallHook; }) (
              args
              // {
                cargoArtifacts = workspaceCargoArtifacts;
                postPatch = cargoVendorTimestamps + (args.postPatch or "");
                nativeBuildInputs = (args.nativeBuildInputs or [ ]) ++ cargoArtifactInputs;
              }
            );

          # Orbit's host and its Bend worker (orbit/docs/HOST.md), which
          # orbit/build.rs compiles. The unit tests run here; the real-PTY test
          # binary, whose checks are ignored here, goes to the tests output for
          # the real-PTY checks. This build sandbox lacks setsid, so eon-test
          # (nix/test-sandbox.nix) runs tests/lifecycle.rs with setsid from
          # util-linux pinned in nix/test-tools.nix.
          orbitPackage =
            assert ghostty.rev == "573c4a21e02311ae87844af26b6a7a179f82858e";
            assert bend.rev == "624dd9f4607cd29b0871a9b96d413bfb11e92f52";
            buildWorkspacePackage {
              pname = workspacePackages.orbit;
              inherit (orbitIdentity) version;
              src = packageSource [
                ./orbit
                ./orbit/crates/client
                ./orbit/crates/protocol
                ./eon/crates/eon-process
                ./eon/crates/eon-test-support
              ];
              cargoLock = workspaceCargoLock;
              outputs = [
                "out"
                "tests"
              ];
              cargoBuildFlags = [
                "--package"
                workspacePackages.orbit
              ];
              cargoTestFlags = [
                "--package"
                workspacePackages.orbit
                "--lib"
                "--test"
                "real_pty"
              ];
              nativeBuildInputs = [
                pkgs.ncurses
                pkgs.pkg-config
              ];
              buildInputs = [ libghosttyVt ];
              inherit (bendBuildEnv) BEND_SOURCE_DIR BEND_BUN BEND_CLANG BEND_NO_TELEMETRY;
              postInstall = ''
                mapfile -t workers < <(find target -type f -path '*/release/build/${workspacePackages.orbit}/*/out/${workspacePackages.orbit}-worker')
                mapfile -t realPty < <(find target -type f -path '*/release/build/${workspacePackages.orbit}/*/out/real_pty-*' -perm -u+x)
                test ''${#workers[@]} = 1
                test ''${#realPty[@]} = 1
                install -Dm755 "''${workers[0]}" "$out/libexec/${workspacePackages.orbit}/${workspacePackages.orbit}-worker"
                install -Dm755 "''${realPty[0]}" "$tests/libexec/real-pty"
                ${lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
                  # Zig numbers libghostty's anonymous data symbols by compiler thread, so
                  # their names differed between hosts; dropping them keeps the release
                  # archive reproducible and every other symbol name for backtraces.
                  objcopy --wildcard --strip-symbol='__anon_*' "$out/bin/${workspacePackages.orbit}"
                ''}
                mkdir -p "$out/share/terminfo"
                ${
                  if pkgs.stdenv.hostPlatform.isDarwin then
                    ''cp -R ${darwinTerminfo}/share/terminfo/. "$out/share/terminfo"''
                  else
                    ''${pkgs.ncurses}/bin/tic -x -o "$out/share/terminfo" ${./orbit/terminfo/eon.terminfo}''
                }
                install -Dm444 ${./orbit/LICENSE} "$out/share/licenses/orbit/LICENSE"
                install -Dm444 ${ghostty}/LICENSE "$out/share/licenses/orbit/ghostty/LICENSE"
                install -Dm444 ${./licenses/libghostty-rs-MIT} "$out/share/licenses/orbit/libghostty-rs/LICENSE"
                install -Dm444 ${bend}/LICENSE "$out/share/licenses/orbit/bend/LICENSE"
              '';
            };
          # The server an outside embedder installs (ORB-C19): orbitPackage's own,
          # with its terminfo on TERMINFO_DIRS as Eon's wrapper puts it, so the
          # server's children find `eon`. Eon's closure excludes it.
          orbitStandalone = pkgs.runCommand "${workspacePackages.orbit}-${orbitIdentity.version}" {
            nativeBuildInputs = [ pkgs.makeWrapper ];
            meta = {
              description = "Persistent terminal session server";
              license = lib.licenses.asl20;
              mainProgram = workspacePackages.orbit;
              platforms = [ system ];
            };
          } ''
            mkdir -p "$out/share"
            ln -s ${orbitPackage}/share/{licenses,terminfo} "$out/share"
            makeWrapper ${orbitPackage}/bin/${workspacePackages.orbit} "$out/bin/${workspacePackages.orbit}" \
              --prefix TERMINFO_DIRS : ${orbitPackage}/share/terminfo
          '';
          # Orbit's repository-governance tool (orbit/docs/DEVELOPMENT.md), for
          # the orbit-governance check. Its source holds no records, so a Beads
          # or orbit/docs edit reruns only the check. eon-test runs its tests.
          orbitGovernance = rustPlatform.buildRustPackage {
            pname = "orbit-governance";
            inherit ((builtins.fromTOML (builtins.readFile ./orbit/tools/governance/Cargo.toml)).package) version;
            src = packageSource [ ./orbit/tools/governance ];
            cargoLock = workspaceCargoLock;
            cargoBuildFlags = [
              "--package"
              "orbit-governance"
            ];
            doCheck = false;
          };
          orbitChecks = import ./nix/orbit-checks.nix {
            inherit pkgs bend orbitPackage eonClosure darwinTerminfo orbitGovernance rustToolchain;
            # The public output, so dropping or misrouting the export fails its check.
            orbitStandalone = self.packages.${system}.orbit;
            lean4 =
              let lean4 = nixpkgs-zig.legacyPackages.${system}.lean4;
              in assert lean4.version == "4.35.0"; lean4;
          };

          venusRuntimeLibraries = [
            pkgs.fontconfig
            pkgs.libxkbcommon
            pkgs.vulkan-loader
            pkgs.wayland
          ];
          venusBuildInputs = lib.optionals pkgs.stdenv.isLinux [
            pkgs.fontconfig
            pkgs.libxkbcommon
            pkgs.wayland
          ];
          venusFonts = [
            pkgs.dejavu_fonts
            pkgs.open-sans
            pkgs.nerd-fonts.symbols-only
            anima.packages.${system}.accelerando-font
          ] ++ lib.optionals pkgs.stdenv.isLinux [ pkgs.noto-fonts-color-emoji ];
          # Font directories are relative to this file, so the relocated bundle finds them too.
          venusFontsConf = pkgs.runCommand "fonts.conf" { } ''
            sed 's|<dir>${builtins.storeDir}/|<dir prefix="relative">|' ${
              pkgs.makeFontsConf {
                fontDirectories = venusFonts;
              }
            } > "$out"
            if grep -F '${builtins.storeDir}/' "$out"; then
              exit 1
            elif test $? != 1; then
              exit 1
            fi
          '';
          # Venus reads Eon's fonts through fontconfig on Linux. On macOS its
          # font database ignores fontconfig and reads EON_VENUS_FONT_DIRS.
          # Both platforms load packaged UI faces from EON_VENUS_UI_FONT_DIR.
          venusFontEnvironment = {
            EON_VENUS_UI_FONT_DIR = "${pkgs.open-sans}/share/fonts/truetype";
          } // (if pkgs.stdenv.isLinux then
            { FONTCONFIG_FILE = "${venusFontsConf}"; }
          else
            { EON_VENUS_FONT_DIRS = lib.concatStringsSep ":" venusFonts; });
          # Venus's hint fit test measures this exact packaged file, not whichever
          # Open Sans the host also has.
          venusTestEnvironment = {
            EON_VENUS_TEST_SANS_FONT = "${pkgs.open-sans}/share/fonts/truetype/OpenSans-Regular.ttf";
            EON_VENUS_TEST_FONT_COLLECTION = "${pkgs.noto-fonts-cjk-sans}/share/fonts/opentype/noto-cjk/NotoSansCJK-VF.otf.ttc";
          };
          venusVulkanDrivers = lib.optionalAttrs pkgs.stdenv.isLinux (
            import ./nix/venus-vulkan-drivers.nix { inherit pkgs; }
          );
          venusEnvironment = {
            set = venusFontEnvironment;
            prefix = lib.optionalAttrs pkgs.stdenv.isLinux {
              LD_LIBRARY_PATH = map (package: "${lib.getLib package}/lib") venusRuntimeLibraries;
              XDG_DATA_DIRS = [ "${venusVulkanDrivers.drivers}/share" ];
            };
          };
          # The driver adapter is a Nix-only distribution input. The bundle
          # relinker removes this entire closure along with the Mesa slice.
          nvidiaDriverRuntime = [
            pkgs.glibc pkgs.stdenv.cc.cc pkgs.wayland pkgs.libdrm
            pkgs.libx11 pkgs.libxext pkgs.libxcb pkgs.libxau pkgs.libxdmcp
            pkgs.libglvnd pkgs.libgbm
          ];
          nvidiaDriverRunpath = lib.makeLibraryPath nvidiaDriverRuntime;
          nvidiaIcdStager = pkgs.runCommand "eon-nvidia-icd-stager" {
            nativeBuildInputs = [ pkgs.makeWrapper pkgs.removeReferencesTo ];
            disallowedRequisites = [ pkgs.binutils pkgs.binutils-unwrapped ];
          } ''
            install -Dm555 ${eonRust}/bin/eon-nvidia-icd "$out/libexec/eon-nvidia-icd"
            # readelf always runs in the C locale. Keep its executable and
            # libraries without adding the full binutils toolchain to Eon.
            install -Dm755 ${pkgs.binutils-unwrapped}/bin/readelf "$out/libexec/readelf"
            remove-references-to -t ${pkgs.binutils-unwrapped} "$out/libexec/readelf"
            ln -s ${lib.getLib pkgs.libglvnd}/lib "$out/glvnd"
            makeWrapper "$out/libexec/eon-nvidia-icd" "$out/bin/eon-nvidia-icd" \
              --append-flags ${lib.escapeShellArg (lib.escapeShellArgs [
                nvidiaDriverRunpath pkgs.glibc.version
                "${pkgs.patchelf}/bin/patchelf"
                "${placeholder "out"}/libexec/readelf"
              ])}
          '';
          venusNvidiaCapture = lib.concatMapStringsSep "\n" (name: ''
            if [[ ''${${name}+x} ]]; then
              export EON_VENUS_SAVED_${name}="+''${${name}}"
            else
              export EON_VENUS_SAVED_${name}=-
            fi
          '') [ "LD_LIBRARY_PATH" "XDG_DATA_DIRS" "VK_DRIVER_FILES" ];
          venusNvidiaLaunch = ''
            if [[ "$#" == 1 && "$1" == --eon-nvidia-diagnose ]]; then
              exec ${nvidiaIcdStager}/bin/eon-nvidia-icd diagnose /
            fi
            if ! nvidia_cache=$(${nvidiaIcdStager}/bin/eon-nvidia-icd prepare / "$$"); then
              echo 'venus: nvidia icd {"state":"fallback","fallback_reason":"stager_unavailable"}' >&2
              nvidia_cache=-
            fi
            if [[ -n "$nvidia_cache" ]]; then
              # Do not rediscover the uncached host ICD through the loader's
              # system directories. Both cache and pinned Mesa ICDs are visible.
              export VK_DRIVER_FILES=${lib.escapeShellArg (lib.concatMapStringsSep ":" (name: "${venusVulkanDrivers.drivers}/share/vulkan/icd.d/${name}_icd.x86_64.json") venusVulkanDrivers.driverNames)}
              if [[ "$nvidia_cache" != - ]]; then
                export LD_LIBRARY_PATH="$nvidia_cache:${nvidiaIcdStager}/glvnd:$LD_LIBRARY_PATH"
                export VK_DRIVER_FILES="$nvidia_cache/share/vulkan/icd.d/nvidia_icd.json:$VK_DRIVER_FILES"
              fi
            fi
            unset nvidia_cache
          '';
          venusPackage =
            buildWorkspacePackage ({
              pname = workspacePackages.venus;
              inherit (venusIdentity) version;
              src = packageSource [
                ./venus
                ./orbit/crates/protocol
                ./runtime/crates/eon-workspace-protocol
                ./eon/crates/eon-process
                ./eon/crates/eon-test-support
              ];
              cargoLock = workspaceCargoLock;
              cargoBuildFlags = [
                "--package"
                workspacePackages.venus
              ];
              nativeBuildInputs = [
                pkgs.makeWrapper
                pkgs.pkg-config
              ];
              buildInputs = venusBuildInputs;
              # A process per test: libtest's shared process lets a font that one
              # test registers in Rune redraw another test's dialog. Then the doctests,
              # which nextest cannot run. Both use the build's profile, target and
              # environment (setEnv), as cargoCheckHook did, so nothing recompiles.
              # Rune loads fontconfig at run time, so on Linux the tests get its path, as
              # in eon-test: alone in a process, a test finds no other test's fonts.
              checkPhase = ''
                runHook preCheck
                venusTestFlags=(--package ${workspacePackages.venus} --offline
                  --target ${pkgs.stdenv.hostPlatform.rust.rustcTarget})
                ${pkgs.rust.envVars.setEnv} ${lib.optionalString pkgs.stdenv.isLinux
                  "LD_LIBRARY_PATH=${lib.getLib pkgs.fontconfig}/lib"} cargo nextest run "''${venusTestFlags[@]}" \
                  --cargo-profile release --build-jobs "$NIX_BUILD_CORES" \
                  --test-threads "$NIX_BUILD_CORES" --show-progress=none --no-fail-fast
                ${pkgs.rust.envVars.setEnv} cargo test --profile release -j "$NIX_BUILD_CORES" \
                  "''${venusTestFlags[@]}" --doc
                runHook postCheck
              '';
              nativeCheckInputs = [ pkgs.cargo-nextest ];
              postInstall = ''
                install -Dm444 ${./venus/LICENSE} "$out/share/licenses/venus/LICENSE"
                install -Dm444 ${./venus/THIRD_PARTY_NOTICES.md} "$out/share/licenses/venus/THIRD_PARTY_NOTICES.md"
              '';
              postFixup = ''
                wrapProgram "$out/bin/eon-venus" \
                  ${lib.optionalString (system == "x86_64-linux") "--run ${lib.escapeShellArg venusNvidiaCapture}"} \
                  ${wrapperArgs venusEnvironment} \
                  ${lib.optionalString (system == "x86_64-linux") "--run ${lib.escapeShellArg venusNvidiaLaunch}"}
              '' + lib.optionalString pkgs.stdenv.isDarwin ''
                # AppKit uses the executable's basename for an unbundled app.
                # Keep the old native binary path for the app bundle and proof tools.
                mkdir -p "$out/libexec"
                mv "$out/bin/.eon-venus-wrapped" "$out/libexec/Eon"
                ln -s ../libexec/Eon "$out/bin/.eon-venus-wrapped"
                substituteInPlace "$out/bin/eon-venus" \
                  --replace-fail "$out/bin/.eon-venus-wrapped" "$out/libexec/Eon"
              '';
            }
            // venusFontEnvironment
            // venusTestEnvironment
            // lib.optionalAttrs pkgs.stdenv.isDarwin {
              # Venus's tests build their font database without
              # EON_VENUS_FONT_DIRS, and on macOS it reads only the system and
              # user font folders, so the tests get a user folder of Eon's fonts.
              preCheck = ''
                export HOME="$TMPDIR/home"
                mkdir -p "$HOME/Library/Fonts"
                ln -s ${lib.concatStringsSep " " venusFonts} "$HOME/Library/Fonts/"
              '';
            });
          yaziPackage =
            assert yazi.rev == yaziIdentity.revision;
            assert lib.assertMsg (yaziCargo.workspace.package.version == yaziIdentity.version)
              "Yazi manifest version does not match the selected Cargo workspace";
            rustPlatform.buildRustPackage {
              pname = "yazi";
              inherit (yaziCargo.workspace.package) version;
              src = yazi;
              # Clear Yazi's preview `folder_lock` when hover clears, changes
              # while hidden (`ui.hide()`), or resumes so an aborted in-flight
              # directory preview load can re-issue instead of sticking on
              # `Loading...` (`eon-r8rn8`).
              # Give each Eon window's Files its own DDS socket, in the directory that
              # `EON_YAZI_DDS_DIR` names (`eon-yody0`).
              patches = [ ./nix/yazi-preview-folder-lock.patch ./nix/yazi-dds-directory.patch ];
              cargoLock = {
                lockFile = "${yazi}/Cargo.lock";
                outputHashes."ratatui-core-0.1.2" = "sha256-wbbG0PbGolztosfuXzVZ6MvgbDRfp8UqmRjvbCDyZFg=";
              };
              cargoBuildFlags = [ "-p" "yazi-fm" "-p" "yazi-cli" ];
              buildInputs = [ pkgs.rust-jemalloc-sys ];
              env = {
                VERGEN_GIT_SHA = builtins.substring 0 7 yazi.rev;
                VERGEN_BUILD_DATE = builtins.concatStringsSep "-" (builtins.match "(.{4})(.{2})(.{2}).*" yazi.lastModifiedDate);
              };
              auditable = true;
              doCheck = false;
              meta = {
                description = "Blazing fast terminal file manager written in Rust, based on async I/O";
                license = lib.licenses.mit;
                mainProgram = "yazi";
                platforms = [ system ];
              };
            };

          # Eon's Helix is built without Steel (EON-C9), which nova-helix enables by
          # default. buildRustPackage reads buildNoDefaultFeatures and buildFeatures
          # only from its own call, so the override sets what its Cargo hook reads.
          mkHelix = includeGrammarIf: (helix.packages.${system}.yazelix_helix.override {
            inherit includeGrammarIf;
          }).overrideAttrs {
            cargoBuildNoDefaultFeatures = true;
            cargoBuildFeatures = [ "git" ];
          };
          defaultGrammars = builtins.fromJSON (builtins.readFile ./nix/helix-default-grammars.json);
          omittedGrammars = builtins.fromJSON (builtins.readFile ./nix/notices/omitted-grammars.json);
          omittedDefaults = builtins.filter (id: builtins.elem id omittedGrammars) defaultGrammars;
          helixPackage =
            assert lib.assertMsg (omittedDefaults == [ ])
              "Curated Helix grammars overlap archive omissions: ${lib.concatStringsSep ", " omittedDefaults}";
            mkHelix (grammar: builtins.elem grammar.name defaultGrammars);
          helixFull = mkHelix (_: true);
          helixFullPackage = pkgs.symlinkJoin {
            name = "helix-full-grammars";
            paths = [ helixFull ];
            meta = (helixFull.meta or { }) // { mainProgram = "hx"; platforms = [ system ]; };
            postBuild = ''
              mkdir -p "$out/share/helix/runtime"
              ln -s ${helixFull.HELIX_DEFAULT_RUNTIME}/grammars "$out/share/helix/runtime/grammars"
            '';
          };

          nushellPackage = managedPackage nushellIdentity pkgs.nushell;
          bashPackage =
            assert bashIdentity.revision == "b8c60bc9ca365f8261fa97900b6fa939f6ebc303";
            assert pkgs.bashInteractive.version == bashIdentity.version;
            pkgs.bashInteractive;
          starshipPackage = managedPackage starshipIdentity pkgs.starship;
          # zoxide runs the fzf that Eon puts first on the terminal PATH, not a compiled-in store
          # path that the relocated bundle cannot reach.
          zoxidePackage = managedPackage zoxideIdentity (pkgs.zoxide.override { withFzf = false; });
          # 0.74.5 is the first fzf that keeps text read together with the leave key (eon-2u82u).
          # Return to the stock package once the nixpkgs pin has it.
          fzfPackage =
            assert fzfIdentity.revision == "c0a193e031f01fb50bf6f7be4381990a3753f7cf";
            assert lib.assertMsg (lib.versionOlder pkgs.fzf.version fzfIdentity.version)
              "nixpkgs has fzf ${pkgs.fzf.version} and Eon's manifest ${fzfIdentity.version}: return to the stock package. fzf 0.76.0 binds alt-z by default, Eon's key for quick search.";
            pkgs.fzf.overrideAttrs {
              inherit (fzfIdentity) version;
              src = githubSource fzfIdentity "sha256-+v3oSlf3HBpPkNqS3QxRV/B1yHYb07/a70WYuS0aopY=";
              vendorHash = "sha256-NojjUf/3c4q4B96eQ/qcI+GdRvHakHUyMRaQ6/IZpEw=";
            };
          pinnedAtuinPackage = managedPackage atuinIdentity pkgs.atuin;
          carapacePackage = managedPackage carapaceIdentity pkgs.carapace;
          lazygitPackage = managedPackage lazygitIdentity pkgs.lazygit;

          shellEnvironmentFor = atuinPackage: eonRust: import ./nix/shell-environment.nix {
            inherit
              pkgs
              starshipPackage
              zoxidePackage
              atuinPackage
              carapacePackage
              eonRust
              ;
          };

          bashLicense = pkgs.runCommand "bash-license" { } ''
            ${pkgs.gnutar}/bin/tar -xOf ${bashPackage.src} bash-5.3/COPYING > "$out"
          '';

          desktopItem = pkgs.makeDesktopItem {
            name = "eon";
            # Matches the Wayland app_id (EON-C16, VEN-C17) and the desktop entry filename stem.
            startupWMClass = "eon";
            desktopName = "Open Eon";
            comment = "Open an Eon window with persistent terminals";
            exec = "eon";
            icon = "eon";
            terminal = false;
            categories = [
              "System"
              "TerminalEmulator"
            ];
            keywords = [
              "terminal"
              "shell"
              "session"
              "workspace"
            ];
            actions.NewWindow = {
              name = "New Eon Window";
              exec = "eon window new";
            };
          };
          # The real fzf, Yazi, Zoxide and Files configuration that Eon Runtime's quick
          # search tests compose under a real Orbit (EON-C18): the Linux eon-tests check and
          # Darwin's eonRust check set them, and eon-test passes the dev shell's through.
          quickSearchTestEnvironment = {
            EON_TEST_QUICK_FZF = "${fzfPackage}/bin/fzf";
            EON_TEST_QUICK_YAZI = "${yaziPackage}/bin/yazi";
            EON_TEST_QUICK_ZOXIDE = "${zoxidePackage}/bin/zoxide";
            EON_TEST_QUICK_FILES_CONFIG = "${filesPopupConfig}";
            EON_TEST_QUICK_YAZI_KEYMAP = "${yazi}/yazi-config/preset/keymap-default.toml";
          };

          # The Files popup's Yazi and its quick search: the EON-C18 pair, which a pending tab
          # opens on quick search, with files opening in a new editor pane. Nothing writes
          # Zoxide history; Eon records a pick. The runtime switches screens through
          # `ya emit-to`, the marker fzf creates at $EON_QUICK_MARKER, and a reserved key
          # bound in $EON_QUICK_FZF_ARGS (exit status $EON_QUICK_LEAVE_STATUS); quick search
          # runs no listener (EON-C10).
          filesPopupConfig = pkgs.runCommand "eon-files-popup-config" { } ''
            mkdir -p "$out/plugins/quick-search.yazi" "$out/plugins/tab-folder.yazi" "$out/plugins/smart-enter.yazi" "$out/plugins/close.yazi"
            cat > "$out/yazi.toml" <<'EOF'
            # Text files open through `eon edit`; a failure stays on screen until Enter.
            [opener]
            edit = [
              { run = '"$EON_FILES_CLI" edit -- %s1 >/dev/null || { printf "Press Enter to return to Files"; read _; }', block = true, desc = "Edit in a new editor pane", for = "unix" },
            ]
            EOF
            cat > "$out/keymap.toml" <<'EOF'
            [mgr]
            prepend_keymap = [
              { on = "<Enter>", run = "plugin smart-enter", desc = "Enter the hovered folder, else open as usual" },
              { on = "<Tab>", run = "plugin quick-search", desc = "Search recent folders" },
              { on = "<S-Tab>", run = "spot", desc = "Spot hovered file" },
              { on = "<A-Enter>", run = "plugin tab-folder", desc = "Use the hovered or current folder for the tab" },
              { on = "<Esc>", run = "plugin close", desc = "Leave a selection, filter or find, else close" },
              { on = "<C-[>", run = "plugin close", desc = "Leave a selection, filter or find, else close" },
              { on = "<C-c>", run = "plugin close", desc = "Leave a selection, filter or find, else close" },
              { on = "<C-s>", run = "escape --view", desc = "Cancel the ongoing search" },
              # Files has one search and one close.
              { on = "Z", run = "noop" },
              { on = "q", run = "noop" },
              { on = "Q", run = "noop" },
            ]
            EOF
            cat > "$out/init.lua" <<'EOF'
            -- A pending tab's pair, and the pair Alt+Z opens, start on quick search.
            if os.getenv("EON_FILES_START") == "quick" then ya.emit("plugin", { "quick-search", "initial" }) end
            for id = 1, 6 do
              Status:children_remove(id, id <= 3 and Status.LEFT or Status.RIGHT)
            end
            Status:children_add(function()
              return tostring(cx.layer) == "mgr" and " Enter Open · Alt+Enter Use folder · Tab Search · Esc Close" or ""
            end, 1000, Status.LEFT)
            EOF
            cat > "$out/plugins/smart-enter.yazi/main.lua" <<'EOF'
            --- @sync entry
            -- Yazi's open rules would edit a folder; Enter moves into a hovered one
            -- instead and otherwise opens as usual (after yazi-rs/plugins smart-enter).
            return {
              entry = function()
                local hovered = cx.active.current.hovered
                ya.emit(hovered and hovered.stat.is_dir and "enter" or "open", {})
              end,
            }
            EOF
            cat > "$out/plugins/quick-search.yazi/main.lua" <<'EOF'
            -- Quick search over Zoxide history: Enter uses the highlighted folder, Tab moves
            -- Files there, and Esc or Ctrl+C closes Files.
            local M = {}

            local cwd = ya.sync(function() return tostring(cx.active.current.cwd) end)

            -- The startup pair's notice of other running windows heads only its first quick
            -- search.
            local notice = ya.sync(function(state)
              if state.noticed then return nil end
              state.noticed = true
              return os.getenv("EON_FILES_NOTICE")
            end)

            local function fail(content)
              ya.notify({ title = "Quick search", content = tostring(content), timeout = 5, level = "error" })
            end

            local function ticket(marker, token)
              if marker and type(token) == "string" and #token <= 80
                and (token == "initial" or token:match("^[0-9]+%-[0-9]+%-[0-9]+$")) then
                return marker .. "." .. token .. ".pending"
              end
            end

            local function pending(path)
              local file = path and io.open(path)
              if not file then return false end
              file:close()
              return true
            end

            -- Publishes a ticket through a fresh sibling temp file and rename, so a
            -- leftover symlink or FIFO at `path` is replaced without ever being opened.
            local published = 0
            local function publish(path, content)
              published = published + 1
              local tmp = string.format("%s.%d.%d.%d.tmp", path, os.time(), published, math.random(0, 999999))
              os.remove(tmp)
              local file, err = io.open(tmp, "w")
              if not file then error("cannot record quick search request: " .. tostring(err)) end
              local wrote, write_err = file:write(content)
              local closed, close_err = file:close()
              if not wrote then
                os.remove(tmp)
                error("cannot record quick search request: " .. tostring(write_err))
              end
              if not closed then
                os.remove(tmp)
                error("cannot record quick search request: " .. tostring(close_err))
              end
              local renamed, rename_err = os.rename(tmp, path)
              if not renamed then
                os.remove(tmp)
                error("cannot record quick search request: " .. tostring(rename_err))
              end
            end

            -- One quick search at a time: Yazi would queue a second behind the shown one and
            -- show it when the first ends. A tokenless Files Tab search records its own
            -- unique pending ticket, holding its token and the `armed` line that fzf's start
            -- action renames onto the marker, so Runtime can observe its startup and
            -- disable reopening without colliding with another invocation.
            local claim = ya.sync(function(state, marker, token, request)
              -- The supervisor may have cancelled while this call waited for Yazi.
              if token and not pending(request) then return "cancelled" end
              if state.searching then
                if token and state.closing then
                  state.reopen = token
                  return "queued"
                end
                return "rejected"
              end
              local files_token
              if not token and marker then
                state.files_sequence = (state.files_sequence or 0) + 1
                files_token = string.format("%d-%d-%06d",
                  os.time(), state.files_sequence, math.random(0, 999999))
                request = ticket(marker, files_token)
                publish(request, files_token .. "\narmed\n")
              end
              state.searching = true
              return "claimed", request, files_token
            end)
            local closing = ya.sync(function(state, marker, request)
              state.closing = true
              -- A tab-folder callback can wait on Runtime while it is waiting for Files.
              if request then os.remove(request) end
              if marker then os.remove(marker) end
            end)
            local release = ya.sync(function(state)
              local reopen = state.reopen
              state.searching, state.closing, state.reopen = nil, nil, nil
              return reopen
            end)

            -- Consumer guard for EON_QUICK_LEAVE_STATUS; pair::LEAVE_STATUS's const assert!
            -- in eon-runtime owns the 3..=125 range.
            local function parse_leave_status(raw)
              local n = raw and raw:match("^[1-9][0-9]*$") and tonumber(raw)
              if n and n >= 3 and n <= 125 then return n end
            end

            local function search(marker, token, fzf_token, request)
              -- A marker an earlier fzf left says nothing: it goes before anything here can
              -- fail, so a failed search never leaves the runtime taking Files for quick
              -- search.
              if marker then os.remove(marker) end
              local history, err = Command("zoxide")
                :arg({ "query", "--list", "--exclude", cwd() })
                :stdout(Command.PIPED)
                :stderr(Command.NULL)
                :spawn()
              if not history then return fail(err) end
              if request and not pending(request) then
                history:start_kill()
                history:wait()
                return
              end

              -- The runtime's fzf arguments, one per line: fzf's start action publishes the
              -- armed ready marker that tells the runtime quick search is up, and its
              -- reserved key ends fzf with $EON_QUICK_LEAVE_STATUS to switch to Files.
              local arguments = {}
              local leave_status = marker and parse_leave_status(os.getenv("EON_QUICK_LEAVE_STATUS")) or nil
              if marker then
                for argument in (os.getenv("EON_QUICK_FZF_ARGS") or ""):gmatch("[^\n]+") do
                  arguments[#arguments + 1] = argument
                end
              end
              local header = notice()
              if header and header ~= "" then arguments[#arguments + 1] = "--header=" .. header end
              if token == "initial" and header ~= nil and pending(request) then
                -- Extend the ready action so a picker that fails to start leaves discovery unclaimed.
                arguments[#arguments + 1] = [[--bind=start:+transform-header([ -n "$EON_FILES_CLI" ] && [ -f "$EON_QUICK_MARKER" ] && "$EON_FILES_CLI" --eon-initial-picker-header initial || printf '%s' "$EON_FILES_NOTICE")]]
              end
              local permit = ui.hide()
              -- fzf reads the history as it arrives instead of waiting for all of it.
              local child, spawn_err = Command("fzf")
                :arg(arguments)
                :env("FZF_DEFAULT_OPTS", "--exact --no-sort --cycle --keep-right --info=inline --layout=reverse "
                  .. "--height=100% --no-clear --border=none --tabstop=1 --expect=tab "
                  .. "--bind=enter:accept-non-empty,ctrl-z:ignore,btab:up --prompt='Quick search > ' "
                  .. "--footer='Enter Use · Tab Browse from here · Esc Close' "
                  .. "--footer-border=none --color=footer:-1")
                :env("FZF_DEFAULT_OPTS_FILE", "")
                :env("EON_QUICK_TOKEN", fzf_token or "")
                :stdin(history:take_stdout())
                :stdout(Command.PIPED)
                :stderr(Command.PIPED)
                :spawn()
              local output, wait_err
              if child then output, wait_err = child:wait_with_output() end
              -- fzf has ended: quick search is no longer up.
              closing(marker, request)
              -- A query that already ended on its own and failed left fzf an empty list.
              local ended = history:try_wait()
              -- No exit needs the rest of the history, so stop and reap the query.
              history:start_kill()
              history:wait()
              local code = output and output.status.code
              local key, target
              if output and output.status.success then
                key, target = output.stdout:match("^([^\n]*)\n(.*)")
                target = target and target:gsub("\n$", "")
                if target == "" then target = nil end
              end
              -- A pick or Esc is reported while Yazi is still hidden: a pending tab's pair
              -- hides as its first pane starts, so fzf's kept last frame (--no-clear) goes
              -- straight to the pane, with no Files frame between.
              local reported, report_err = pcall(function()
                if code == 130 then
                  require("tab-folder").close()
                elseif target and key ~= "tab" then
                  require("tab-folder").set(target)
                end
              end)
              permit:drop()
              if not reported then fail(report_err) end
              if ended and not ended.success then
                fail("zoxide query exited with status " .. tostring(ended.code))
              end
              if not output then return fail(spawn_err or wait_err) end
              -- 1 is Tab with no result, and $EON_QUICK_LEAVE_STATUS the runtime's switch
              -- to Files: Files stays where it is.
              if code == 130 or code == 1 or (leave_status and code == leave_status) then return end
              if not output.status.success then return fail(output.stderr) end
              if target and key == "tab" then ya.emit("cd", { target, raw = true }) end
            end

            function M:entry(job)
              local marker = os.getenv("EON_QUICK_MARKER")
              if marker == "" then marker = nil end
              local token = job and job.args[1]
              if token == "" then token = nil end
              local request = ticket(marker, token)
              local claimed, disposition, claimed_request, files_token =
                pcall(claim, marker, token, request)
              if not claimed then
                if token and request then os.remove(request) end
                fail(disposition)
                return
              end
              if disposition == "queued" or disposition == "cancelled" then return end
              if disposition ~= "claimed" then
                -- Only a ticketed request is Runtime's own pending file to remove.
                if token and request then os.remove(request) end
                return
              end
              request = claimed_request

              local ok, err = pcall(search, marker, token, files_token or token, request)
              if not ok and marker then os.remove(marker) end
              if request then os.remove(request) end
              local reopen = release()
              if pending(ticket(marker, reopen)) then ya.emit("plugin", { "quick-search", reopen }) end
              if not ok then fail(err) end
            end

            return M
            EOF
            cat > "$out/plugins/tab-folder.yazi/main.lua" <<'EOF'
            -- Alt+Enter: use the hovered or current folder for this popup's Eon tab without
            -- moving Yazi. Also the pick and close for quick search and Esc.
            local M = {}

            local target = ya.sync(function()
              local current = cx.active.current
              local hovered = current.hovered
              local url = (hovered and hovered.stat.is_dir and hovered.url or current.cwd).physical
              return url.spec.is_regular and tostring(url) or nil
            end)

            local function notify(content, level)
              ya.notify({ title = "Tab folder", content = content, timeout = level == "info" and 3 or 5, level = level })
            end

            local function ran(output, err)
              if not output then return nil, tostring(err) end
              if output.status.success then return output end
              local detail = output.stderr:gsub("%s+$", "")
              return nil, detail ~= "" and detail or "eon exited with status " .. tostring(output.status.code)
            end

            -- This terminal's popup ID, false when a readable snapshot does not list it, or nil
            -- and why when the snapshot cannot be read. After a supervisor recovery EON_TAB can
            -- name another tab, so act only while that tab still lists this terminal among its
            -- popups.
            local function popup(eon, tab)
              local terminal = (os.getenv("EON_TERMINAL") or ""):match("^([^.]+)%.")
              if not terminal then return false end
              local output, failure = ran(Command(eon):arg({ "session", "--json" }):output())
              if not output then return nil, failure end
              local ok, snapshot = pcall(ya.json_decode, output.stdout)
              if not ok or type(snapshot) ~= "table" then
                return nil, "eon session --json returned no readable session"
              end
              for _, item in ipairs(snapshot.tabs or {}) do
                if item.id == tab then
                  for _, entry in ipairs(item.popups or {}) do
                    if entry.terminal == terminal then return entry.id end
                  end
                end
              end
              return false
            end

            -- Calls `eon ARGS...` for this popup's tab with its popup ID, or notifies why not. A
            -- Yazi that is no longer a listed popup calls `unlisted` instead, when given.
            local function act(arguments, unlisted)
              local eon, tab = os.getenv("EON_FILES_CLI"), os.getenv("EON_TAB")
              if not eon or eon == "" or not tab or tab == "" then
                if unlisted then return unlisted() end
                return notify("This Yazi is not an Eon Files popup", "error")
              end
              local id, failure = popup(eon, tab)
              if id == nil then return notify(failure ~= "" and failure or "eon session failed", "error") end
              if not id then
                if unlisted then return unlisted() end
                return notify("This Yazi is no longer a popup of tab " .. tab, "error")
              end
              local output, err = ran(Command(eon):arg(arguments(tab, id)):output())
              if not output then return notify(err, "error") end
              return true
            end

            function M.set(dir)
              if act(function(tab) return { "tab", "directory", tab, "--", dir } end) then
                notify("Set to " .. dir, "info")
              end
            end

            -- A Yazi its tab no longer lists, as after a supervisor recovery, has no popup to
            -- hide, so closing quits it.
            function M.close()
              act(function(_, id) return { "popup", "hide", id } end, function() ya.emit("quit", {}) end)
            end

            function M:entry()
              local dir = target()
              if not dir then return notify("Not a folder on disk", "error") end
              M.set(dir)
            end

            return M
            EOF
            cat > "$out/plugins/close.yazi/main.lua" <<'EOF'
            -- Esc and Ctrl+C: leave a visual mode, selection, filter, find or search
            -- first, as Yazi's escape does; otherwise close Files.
            local M = {}

            local busy = ya.sync(function()
              local tab = cx.active
              return not tab.mode.is_normal or #tab.selected > 0 or tab.finder ~= nil
                or tab.current.files.filter ~= nil or tab.current.cwd.spec.is_view
            end)

            function M:entry()
              if busy() then return ya.emit("escape", {}) end
              require("tab-folder").close()
            end

            return M
            EOF
          '';

          eonMeta = {
            description = "Native sessions with persistent terminals";
            license = lib.licenses.asl20;
            mainProgram = "eon";
            platforms = [ system ];
          };
          # This build is shared by product compositions; tool selection belongs below.
          # localAtuin names a local composition's own Atuin (EON_LOCAL_ATUIN in eon's
          # build.rs), null in the published ones, which alone run the checks.
          eonRustFor = localAtuin:
            assert workspaceVersions;
            assert nixpkgs.rev == "567a49d1913ce81ac6e9582e3553dd90a955875f";
            assert ratconfig.rev == ratconfigIdentity.revision;
            assert anima.rev == animaIdentity.revision;
            assert lib.assertMsg ((builtins.fromTOML (builtins.readFile "${anima}/Cargo.toml")).package.version == animaIdentity.version)
              "Anima manifest version does not match the selected Cargo package";
            buildWorkspacePackage ({
              pname = "eon-rust";
              inherit (eonCargo.package) version;
              src = workspaceSource;
              cargoLock = workspaceCargoLock;
              cargoBuildFlags = [
                "--package"
                "eon"
              ];
              doCheck = localAtuin == null && !pkgs.stdenv.isLinux;
              meta = eonMeta;
            } // lib.optionalAttrs (localAtuin != null) {
              EON_LOCAL_ATUIN = localAtuin;
            } // lib.optionalAttrs pkgs.stdenv.isDarwin (quickSearchTestEnvironment // {
              cargoTestFlags = [
                "--package"
                "eon"
                "--package"
                "eon-runtime"
              ];
              # Eon Runtime's lease tests run this Orbit, including the ignored one
              # that measures it under PTY load.
              ORBIT_BIN = "${orbitPackage}/bin/${workspacePackages.orbit}";
              preCheck = ''
                # macOS socket paths hold 103 bytes, so the tests' runtime
                # roots need a TMPDIR of at most 7 bytes. Each build takes
                # its own, since /tmp is shared by every build user.
                eonTestBuildTmpdir="$TMPDIR"
                eonTestTmpdir=
                for name in {0..9} {a..z}; do
                  if mkdir -m 700 "/tmp/e$name" 2>/dev/null; then
                    eonTestTmpdir="/tmp/e$name"
                    export TMPDIR="$eonTestTmpdir"
                    break
                  fi
                done
                test "$TMPDIR" != "$eonTestBuildTmpdir"
                eonTestCleanup() {
                  if [ -n "''${eonTestTmpdir:-}" ]; then
                    rm -rf "$eonTestTmpdir"
                  fi
                }
                # A failed check, in the hook or in postCheck, stops before
                # postCheck's cleanup, so failureHooks runs it instead.
                failureHooks+=(eonTestCleanup)
              '';
              # A process per test, as on Linux: libtest's shared process lets one
              # test's process-wide state reach another's. The tests run in parallel;
              # the ignored ones measure timing or load the machine, so they run
              # afterwards one at a time; then the doctests, which nextest cannot run.
              # All three use the build's profile, target and environment (setEnv),
              # as cargoCheckHook did, so nothing recompiles.
              checkPhase = ''
                runHook preCheck
                eonTestFlags=(--target ${pkgs.stdenv.hostPlatform.rust.rustcTarget} --offline)
                concatTo eonTestFlags cargoTestFlags
                # Nextest's -j is --test-threads; its build jobs have their own flag.
                eonNextestFlags=(--cargo-profile release --build-jobs "$NIX_BUILD_CORES"
                  "''${eonTestFlags[@]}" --show-progress=none --no-fail-fast)
                ${pkgs.rust.envVars.setEnv} cargo nextest run "''${eonNextestFlags[@]}" \
                  --test-threads "$NIX_BUILD_CORES" -E '${r9ProductFilter}'
                ${pkgs.rust.envVars.setEnv} cargo nextest run "''${eonNextestFlags[@]}" \
                  --run-ignored only --test-threads 1
                ${pkgs.rust.envVars.setEnv} cargo test --profile release -j "$NIX_BUILD_CORES" \
                  "''${eonTestFlags[@]}" --doc
                runHook postCheck
              '';
              postCheck = ''
                eonTestCleanup
                eonTestTmpdir=
                export TMPDIR="$eonTestBuildTmpdir"
              '';
              # Runtime tests paste printed commands into Eon's Nushell.
              nativeCheckInputs = [ nushellPackage pkgs.cargo-nextest venusRuneGraphCheck ];
            }));
          eonHelix =
            assert helix.rev == helixIdentity.revision;
            assert lib.assertMsg (helixCargo.workspace.package.version == helixIdentity.version)
              "Helix manifest version does not match the selected Cargo workspace package";
            {
              environment.set.EON_HX = "${helixPackage}/bin/hx";
              bundleFallbacks = [
                {
                  link = "${helixPackage}/bin/runtime";
                  target = helixPackage.HELIX_DEFAULT_RUNTIME;
                }
              ];
              postInstall = ''
                ln -s eon "$out/bin/eon-hx"
                ln -s "../../../bin/eon-hx" "$out/libexec/eon/bin/hx"
                install -Dm444 ${helix}/LICENSE "$out/share/licenses/eon/helix/LICENSE"
              '';
            };
          eonComponents = {
            environment = {
              EON_ORBIT = "${orbitPackage}/bin/${workspacePackages.orbit}";
              EON_VENUS = "${venusPackage}/bin/eon-venus";
              EON_CODEXBAR = "${codexbarPackage}/bin/CodexBarCLI";
              EON_ANIMA = "${animaPackage}/bin/anima";
              # `eon update --check` asks GitHub through this curl, never PATH's.
              EON_CURL = "${pkgs.curlMinimal}/bin/curl";
              EON_INFOCMP = "${pkgs.ncurses}/bin/infocmp";
              EON_NU = "${nushellPackage}/bin/nu";
              EON_BASH = "${bashPackage}/bin/bash";
              EON_YAZI = "${yaziPackage}/bin/yazi";
              EON_FILES_CONFIG = "${filesPopupConfig}";
              EON_YA = "${yaziPackage}/bin/ya";
              EON_LAZYGIT = "${lazygitPackage}/bin/lazygit";
            };
            terminfo = "${orbitPackage}/share/terminfo";
          };
          eonEnvironment = components: tools: out: tools.environment // {
            set = components.environment // {
              EON_ICON = "${out}/share/eon/eon-icon-256.rgba";
              EON_NU_VENDOR_AUTOLOAD = "${out}/libexec/eon/shell/nu";
              EON_BASH_RC = "${out}/libexec/eon/shell/eon.bashrc";
              EON_SESSION_BIN = "${out}/libexec/eon/bin";
            } // (tools.environment.set or { });
            prefix.TERMINFO_DIRS = [ components.terminfo ];
          };
          eonLaunchWrapper = import ./nix/eon-launch-wrapper.nix { inherit lib wrapperArgs; };
          eonWrapperFragment = tools: eonLaunchWrapper {
            program = "${placeholder "out"}/bin/eon";
            environment = eonEnvironment eonComponents tools (placeholder "out");
            macosApp = pkgs.stdenv.isDarwin;
          };
          macosApp = import ./nix/macos-app.nix {
            inherit pkgs nushellPackage bashPackage venusPackage venusEnvironment wrapperArgs eonLaunchWrapper;
            inherit (eonCargo.package) version;
          };
          composeEon = { atuinPackage, eonRust }: pname: tools:
            pkgs.stdenvNoCC.mkDerivation {
              inherit pname;
              inherit (eonRust) version;
              meta = eonMeta;
              dontUnpack = true;
              dontConfigure = true;
              dontBuild = true;
              # The Rust build already fixes the executable, including its Darwin signature.
              dontStrip = true;
              dontPatchELF = true;
              passthru = { inherit eonRust; inherit (eonRust) cargoArtifacts; };
              nativeBuildInputs = [
                pkgs.copyDesktopItems
                pkgs.makeWrapper
              ];
              desktopItems = [ desktopItem ];
              installPhase = ''
                runHook preInstall
                install -Dm755 ${eonRust}/bin/eon "$out/bin/eon"
                runHook postInstall
              '';
              postInstall = ''
                for size in 16 24 32 48 64 128 256 512; do
                  icon_dir="$out/share/icons/hicolor/''${size}x''${size}/apps"
                  mkdir -p "$icon_dir"
                  ${pkgs.imagemagick}/bin/magick ${./assets/eon.png} \
                    -filter Box -resize "''${size}x''${size}" "$icon_dir/eon.png"
                done
                # The Eon Bar's icon: the mark in its own colours, centred in a 256x256 square,
                # as raw 8-bit RGBA with premultiplied alpha.
                mkdir -p "$out/share/eon"
                ln -s ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt "$out/share/eon/update-ca-bundle.crt"
                ${pkgs.imagemagick}/bin/magick ${./assets/eon.png} -trim +repage -background none \
                  -set option:side '%[fx:max(w,h)]' -gravity center -extent '%[side]x%[side]' \
                  -filter Box -resize 256x256 -channel RGB -fx 'u*u.a' +channel -depth 8 \
                  "rgba:$out/share/eon/eon-icon-256.rgba"
                test "$(stat -c %s "$out/share/eon/eon-icon-256.rgba")" = 262144
                for command in nu bash yazi ya lazygit lg; do
                  ln -s eon "$out/bin/eon-$command"
                done
                mkdir -p "$out/libexec/eon/bin"
                for command in nu bash yazi ya lazygit; do
                  ln -s "../../../bin/eon-$command" "$out/libexec/eon/bin/$command"
                done
                for command in nu bash lazygit; do
                  ln -s "../../../bin/eon-$command" "$out/libexec/eon/bin/eon-$command"
                done
                ln -s ${starshipPackage}/bin/starship "$out/libexec/eon/bin/starship"
                ln -s ${zoxidePackage}/bin/zoxide "$out/libexec/eon/bin/zoxide"
                ln -s ${fzfPackage}/bin/fzf "$out/libexec/eon/bin/fzf"
                ln -s ${animaPackage}/bin/anima "$out/libexec/eon/bin/anima"
                # A terminal's own build answers `eon` there after the profile changes.
                ln -s "../../../bin/eon" "$out/libexec/eon/bin/eon"
                ln -s "../../../bin/eon" "$out/libexec/eon/bin/eon-files"
                ln -s "../../../bin/eon" "$out/libexec/eon/bin/eon-commands"
                ln -s "../../../bin/eon" "$out/libexec/eon/bin/eon-sessions"
                ln -s ${carapacePackage}/bin/carapace "$out/libexec/eon/bin/carapace"
                # Last on the terminal PATH, so an Atuin on the host's PATH wins (EON-C9).
                mkdir "$out/libexec/eon/atuin-fallback"
                ln -s ${atuinPackage}/bin/atuin "$out/libexec/eon/atuin-fallback/atuin"
                cp -r ${shellEnvironmentFor atuinPackage eonRust} "$out/libexec/eon/shell"
                install -Dm444 ${./LICENSE} "$out/share/licenses/eon/LICENSE"
                install -Dm444 ${./eon/skills/eon/SKILL.md} "$out/share/eon/skills/eon/SKILL.md"
                install -Dm444 ${./runtime/LICENSE} "$out/share/licenses/eon/eon-runtime/LICENSE"
                install -Dm444 ${./runtime/NOTICE} "$out/share/licenses/eon/eon-runtime/NOTICE"
                install -Dm444 ${anima}/LICENSE "$out/share/licenses/eon/anima/LICENSE"
                install -Dm444 ${./licenses/accelerando-MIT} "$out/share/licenses/eon/accelerando/LICENSE"
                install -Dm444 ${accelerandoGrant.path} "$out/share/licenses/eon/accelerando/grant.json"
                install -Dm444 ${nushellPackage.src}/LICENSE "$out/share/licenses/eon/nushell/LICENSE"
                install -Dm444 ${bashLicense} "$out/share/licenses/eon/bash/COPYING"
                install -Dm444 ${starshipPackage.src}/LICENSE "$out/share/licenses/eon/starship/LICENSE"
                install -Dm444 ${zoxidePackage.src}/LICENSE "$out/share/licenses/eon/zoxide/LICENSE"
                install -Dm444 ${fzfPackage.src}/LICENSE "$out/share/licenses/eon/fzf/LICENSE"
                install -Dm444 ${atuinPackage.src}/LICENSE "$out/share/licenses/eon/atuin/LICENSE"
                install -Dm444 ${carapacePackage.src}/LICENSE "$out/share/licenses/eon/carapace/LICENSE"
                install -Dm444 ${yazi}/LICENSE "$out/share/licenses/eon/yazi/LICENSE"
                install -Dm444 ${lazygitPackage.src}/LICENSE "$out/share/licenses/eon/lazygit/LICENSE"
              '' + (tools.postInstall or "") + lib.optionalString pkgs.stdenv.isDarwin ''
                cp -R ${macosApp}/Applications "$out/Applications"
                chmod -R u+w "$out/Applications"
                ln -s "$out/bin/eon" "$out/Applications/Eon.app/Contents/Resources/bin/eon"
                printf '%s' "$out/bin/eon" > "$out/Applications/Eon.app/Contents/Resources/eon-command"
              '';
              postFixup = ''
                substituteInPlace "$out/share/applications/eon.desktop" \
                  --replace-fail 'Exec=eon' "Exec=$out/bin/eon"
              '' + eonWrapperFragment tools;
            };
          eonNoHelix = {
            environment.unset = [ "EON_HX" ];
          };
          # Everything that follows from the bundled Atuin, for the published products and for a
          # local composition's `override { atuinPackage = …; }` alike (EON-C2). A local one
          # reports its own Atuin and assembly identity, and its receipt claims no published
          # revision or attribute (EON-C41).
          eonWith = { atuinPackage }:
            let
              inherit (atuinPackage) version;
              local = atuinPackage.drvPath != pinnedAtuinPackage.drvPath;
              localAtuin =
                assert lib.assertMsg
                  (builtins.match "[!-~]+" version != null && !lib.hasInfix builtins.storeDir version)
                  "atuinPackage's version must be printable ASCII without spaces or store paths";
                "${version} ${builtins.hashString "sha256" atuinPackage.drvPath}";
              attribute = name: if local then null else "packages.${system}.${name}";
              compose = composeEon { inherit atuinPackage eonRust; };
              eonRust = eonRustFor (if local then localAtuin else null);
              eonPackage = compose "eon" eonHelix;
              eonNoHelixPackage = compose "eon-no-helix" eonNoHelix;
              # Check the receipt-bearing candidate to avoid a dependency cycle with the gated product.
              eonNoHelixCandidate = withSourceReceipt (attribute "no-helix") eonNoHelixPackage;
              noHelixClosureCheck = import ./nix/no-helix-closure.nix {
                inherit pkgs system helixPackage;
                package = eonNoHelixCandidate;
                attribute = attribute "no-helix";
              };
            in
            {
              inherit eonRust eonPackage eonNoHelixPackage noHelixClosureCheck;
              eonProduct = withSourceReceipt (attribute "default") eonPackage;
              eonNoHelixProduct = eonNoHelixCandidate.overrideAttrs (old: {
                buildCommand = ''
                  test -e ${noHelixClosureCheck}
                '' + old.buildCommand;
              });
            };
          inherit (eonWith { atuinPackage = pinnedAtuinPackage; })
            eonRust eonPackage eonNoHelixPackage noHelixClosureCheck eonProduct;
          updateLaunchEnvironmentCheck =
            assert lib.hasSuffix (eonWrapperFragment eonHelix) eonPackage.postFixup;
            assert lib.hasSuffix (eonWrapperFragment eonNoHelix) eonNoHelixPackage.postFixup;
            import ./nix/update-launch-environment-check.nix {
              inherit pkgs rustToolchain eonEnvironment eonComponents eonHelix eonNoHelix eonLaunchWrapper wrapperArgs;
            };
          unsafePolicyCheck = import ./nix/unsafe-policy-check.nix { inherit pkgs rustToolchain; };
          lintCheck = import ./nix/lint-check.nix { inherit pkgs; };
          pinLatestReleaseCheck = import ./nix/pin-latest-release-check.nix { inherit pkgs rustToolchain; };
          eonTestArgs = {
            pname = "eon-tests";
            inherit (eonCargo.package) version;
            src = workspaceSource;
            cargoVendorDir = null;
            cargoDeps = rustPlatform.importCargoLock workspaceCargoLock;
            postPatch = cargoVendorTimestamps;
            strictDeps = true;
            doIncludeCrossToolchainEnv = false;
            CARGO_PROFILE = "dev";
            CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
            cargoExtraArgs = "--locked --offline --target ${pkgs.stdenv.hostPlatform.rust.rustcTarget} -p eon -p eon-runtime -p rota-cli -p eon-boat -p eon-process";
            nativeBuildInputs = [ rustPlatform.cargoSetupHook ];
          };
          # Release artifacts cannot cover dev-profile tests; cache their dependencies separately.
          eonTestCargoArtifacts = craneLib.buildDepsOnly (eonTestArgs // {
            src = checkedDependencySource;
            buildPhaseCargoCommand = "cargoWithProfile test ${eonTestArgs.cargoExtraArgs} --no-run";
            doCheck = false;
            installCargoArtifactsMode = "use-symlink";
          });
          testTools = import ./nix/test-tools.nix { inherit pkgs; };
          packagedNextest = (craneLib.overrideScope (_: _: {
            inherit inheritCargoArtifactsHook;
          })).cargoNextest;
          eonTestCheckArgs = eonTestArgs // {
            cargoArtifacts = eonTestCargoArtifacts;
            doInstallCargoArtifacts = false;
            allowedReferences = [ ];
            ORBIT_BIN = "${orbitPackage}/bin/${workspacePackages.orbit}";
            cargoNextestExtraArgs = ''--config-file ${./.config/nextest.toml} --profile nix-eon-check --no-fail-fast --no-tests fail --test-threads "$NIX_BUILD_CORES"'';
          };
          eonTests = packagedNextest (eonTestCheckArgs // quickSearchTestEnvironment // {
            # Build sandboxes without unprivileged user namespaces (GitHub's Ubuntu runners) skip
            # the bwrap PID-namespace test with a diagnostic; hosts that have them still run it, and
            # eon-test does not set this, so it fails there when bwrap cannot start (eon-w5udv).
            ROTA_TEST_ALLOW_NO_BWRAP = "1";
            nativeCheckInputs = [
              venusRuneGraphCheck
              nushellPackage # Runtime command round-trips.
              pkgs.jq # Test inventory in preCheck.
            ] ++ testTools.common;
            cargoNextestExtraArgs = eonTestCheckArgs.cargoNextestExtraArgs + " -E '${r9ProductFilter}'";
            preCheck = ''
              eonTestBuildTmpdir="$TMPDIR"
              export TMPDIR=/dev/shm
              # The exported inventory needs no Rust toolchain in its cache closure.
              (
                set -o pipefail
                cargo nextest list --cargo-profile "$CARGO_PROFILE" ${eonTestArgs.cargoExtraArgs} \
                  --config-file ${./.config/nextest.toml} --profile nix-eon-check \
                  -E '${r9ProductFilter}' --message-format json | jq -ce '
                    (."rust-build-meta".platforms | .host.libdir, .targets[].libdir) =
                      {status: "unavailable", reason: "build-only"}
                  '
              ) > "$out/test-list.json"
            '';
            postCheck = ''
              cargo nextest run --cargo-profile "$CARGO_PROFILE" ${eonTestArgs.cargoExtraArgs} \
                --config-file ${./.config/nextest.toml} --no-fail-fast --run-ignored only \
                -E 'not ((package(rota-cli) & (binary(run) | test(=run::tests::stop_reports_survivors_then_empties_the_scope) | test(=run::tests::only_processes_in_the_scope_are_held) | test(=run::tests::a_taken_unit_name_is_never_signalled) | test(=cleanup::tests::nondumpable_child) | test(=cleanup::tests::interrupted_removal_child) | test(=cleanup::tests::mount_boundary_child))) | (package(eon-boat) & test(=active_legacy_and_native_waiters_run_exclusively_and_finish)))' \
                --test-threads 1 --no-tests fail --success-output immediate
              cargo test --profile "$CARGO_PROFILE" ${eonTestArgs.cargoExtraArgs} --doc
              export TMPDIR="$eonTestBuildTmpdir"
            '';
          });
          eonR9Compat = packagedNextest (eonTestCheckArgs // {
            pname = "eon-r9-compat";
            EON_R9_BASELINE_CLI = r9BaselineCli;
            nativeCheckInputs = testTools.common;
            cargoNextestExtraArgs = eonTestCheckArgs.cargoNextestExtraArgs + " -E '${r9CompatFilter}' --success-output immediate";
            preCheck = "export TMPDIR=/dev/shm";
          });
          accelerandoGrant = import ./nix/notices/accelerando-grant.nix { inherit lib; };
          accelerandoCheck = import ./nix/accelerando-check.nix {
            inherit pkgs anima noticeTool;
            grant = accelerandoGrant;
          };
          # The Nix package, and on macOS its Eon.app, cannot build without Accelerando.
          accelerandoPackageCheck = package: accelerandoCheck {
            inherit (package) name;
            program = "${package}/libexec/eon/bin/anima";
            fontsConf = venusFontsConf;
            wiring = ''
              grep -qF ${venusPackage}/bin/eon-venus ${package}/bin/eon \
                || fail "eon does not launch the checked Venus"
              grep -qF ${lib.escapeShellArg (if pkgs.stdenv.isLinux then "${venusFontsConf}"
                else venusFontEnvironment.EON_VENUS_FONT_DIRS)} \
                ${venusPackage}/bin/eon-venus || fail "Venus does not use the checked fonts"
              ${package}/libexec/eon/bin/anima --help | grep -qxE '[[:space:]]*accelerando' \
                || fail "anima --help lists no accelerando style"
            '' + lib.optionalString pkgs.stdenv.isLinux ''
              # The installed desktop item points at this eon.
              for file in ${desktopItem}/share/applications/*.desktop; do
                sed 's|Exec=eon|Exec=${package}/bin/eon|g' "$file" \
                  | cmp - ${package}/share/applications/"''${file##*/}" \
                  || fail "''${file##*/} is not its desktop item"
              done
              test ! -e ${package}/share/applications/eon-rune-preview.desktop || fail "preview desktop entry remains"
              grep -qxF 'Name=Open Eon' ${package}/share/applications/eon.desktop \
                || fail "eon.desktop is not the Open Eon entry"
              grep -qxF 'StartupWMClass=eon' ${package}/share/applications/eon.desktop \
                || fail "eon.desktop StartupWMClass is not eon"
            '' + lib.optionalString pkgs.stdenv.isDarwin ''
              test ${package}/Applications/Eon.app/Contents/Resources/bin/eon \
                -ef ${package}/bin/eon || fail "Eon.app does not launch the checked eon"
              test "$(cat ${package}/Applications/Eon.app/Contents/Resources/eon-command)" \
                = ${package}/bin/eon || fail "Eon.app does not locate the checked eon package"
            '';
          };
          # The Nix-free archive's exact tree; its relinked programs cannot run here.
          accelerandoArchiveCheck = accelerandoCheck {
            name = "archive";
            root = bundleRelink.tree;
            program = builtins.unsafeDiscardStringContext "${animaPackage}/bin/anima";
            fontsConf = builtins.unsafeDiscardStringContext "${venusFontsConf}";
          };
          # The installed product: the composition's files and the source receipt that
          # `eon update --check` reads (EON-C41 Provenance). The receipt names this
          # flake's revision, so it stays outside the Rust build: a commit that
          # changes no source rebuilds only this. A null attribute marks a local
          # composition, whose receipt names no revision and which skips Eon's tests.
          withSourceReceipt = attribute: package: pkgs.runCommand package.name {
            inherit (package) version meta;
            # Landing tooling roots the release dependency cache through checks.default.
            passthru = { inherit (package) eonRust cargoArtifacts; };
          } ''
            test -e ${accelerandoPackageCheck package}
            ${lib.optionalString (pkgs.stdenv.isLinux && attribute != null) ''
              test -s ${eonTests}/test-list.json
            ''}
            mkdir -p "$out/share"
            for entry in ${package}/*; do
              if [ "''${entry##*/}" != share ]; then
                ln -s "$entry" "$out/"
              fi
            done
            for entry in ${package}/share/*; do
              ln -s "$entry" "$out/share/"
            done
            # `eon versions` opens with `eon VERSION BUILD`.
            read -r _ _ build < <(${package}/bin/eon versions)
            if [[ ! "$build" =~ ^g1-[0-9a-f]{32}$ ]]; then
              echo "eon versions reported no build identity: $build" >&2
              exit 1
            fi
            printf '{"schema_version":1,"repository":"https://github.com/eonterm/eon","revision":%s,"build":"%s","platform":"%s","attribute":%s}\n' \
              ${lib.escapeShellArg (builtins.toJSON (if attribute == null then null else self.rev or null))} \
              "$build" ${system} \
              ${lib.escapeShellArg (builtins.toJSON attribute)} > "$out/share/eon-source-receipt.json"
          '';
          requireProductVersion = product:
            assert lib.assertMsg (product ? version && product.version == eonCargo.package.version)
              "Eon product version must match eon/crates/eon/Cargo.toml";
            product;
          # eonbase is Eon's executable under its own name, which selects the eonbase
          # command line. It copies eonPackage's built executable rather than compiling
          # and testing the eon crate again, and copies rather than links so its closure
          # stays free of eonPackage (the eonbase-closure check).
          eonbasePackage =
            assert manifest.composition.services == [ orbitIdentity.id ];
            assert manifest.composition.clients == [ venusIdentity.id ];
            pkgs.runCommand "eonbase-${eonCargo.package.version}" {
              nativeBuildInputs = [ pkgs.makeWrapper ];
              meta = {
                description = "Reusable Eon terminal product";
                license = lib.licenses.asl20;
                mainProgram = "eonbase";
                platforms = [ system ];
              };
            } ''
              ${lib.optionalString pkgs.stdenv.isLinux ''
                test -s ${eonTests}/test-list.json
              ''}
              install -Dm755 ${eonPackage}/bin/.eon-wrapped "$out/bin/eonbase"
              install -Dm444 ${./LICENSE} "$out/share/licenses/eonbase/LICENSE"
              install -Dm444 ${./runtime/LICENSE} "$out/share/licenses/eonbase/eon-runtime/LICENSE"
              install -Dm444 ${./runtime/NOTICE} "$out/share/licenses/eonbase/eon-runtime/NOTICE"
              wrapProgram "$out/bin/eonbase" \
                --set EON_ORBIT "${orbitPackage}/bin/${workspacePackages.orbit}" \
                --set EON_VENUS "${venusPackage}/bin/eon-venus" \
                --unset EON_SESSION_BIN \
                --prefix TERMINFO_DIRS : "${orbitPackage}/share/terminfo"
            '';
          eonClosure = pkgs.closureInfo { rootPaths = [ eonPackage ]; };
          eonbaseClosure = pkgs.closureInfo { rootPaths = [ eonbasePackage ]; };
          coinstalledProducts = pkgs.buildEnv {
            name = "eon-products-profile-check";
            paths = [ eonPackage eonbasePackage ];
          };
          eonbaseClosureCheck = pkgs.runCommand "eonbase-closure-check" { } ''
            test -x ${coinstalledProducts}/bin/eon
            test -x ${coinstalledProducts}/bin/eonbase
            for product in ${eonPackage}/bin/eon ${eonbasePackage}/bin/eonbase; do
              grep -qxF "export EON_VENUS='${venusPackage}/bin/eon-venus'" "$product"
              if grep -q '^export EON_VENUS_RUNE_PREVIEW=' "$product"; then exit 1; fi
            done
            for required in ${orbitPackage} ${venusPackage}; do
              ${pkgs.gnugrep}/bin/grep -Fx "$required" ${eonbaseClosure}/store-paths
            done
            for forbidden in \
              ${eonPackage} \
              ${codexbarPackage} \
              ${animaPackage} \
              ${nushellPackage} ${bashPackage} \
              ${starshipPackage} ${zoxidePackage} ${pinnedAtuinPackage} ${carapacePackage} \
              ${fzfPackage} ${helixPackage} ${yaziPackage} ${lazygitPackage}; do
              if ${pkgs.gnugrep}/bin/grep -Fx "$forbidden" ${eonbaseClosure}/store-paths; then
                exit 1
              elif test $? != 1; then
                exit 1
              fi
            done
            ${lib.optionalString pkgs.stdenv.isLinux ''
              for forbidden in ${lib.escapeShellArgs venusVulkanDrivers.forbiddenPaths}; do
                for paths in ${eonbaseClosure}/store-paths ${eonClosure}/store-paths; do
                  if ${pkgs.gnugrep}/bin/grep -Fx "$forbidden" "$paths"; then exit 1; elif test $? != 1; then exit 1; fi
                done
              done
            ''}
            test ! -e ${eonbasePackage}/libexec/eon
            ${pkgs.gnugrep}/bin/grep -F 'unset EON_SESSION_BIN' ${eonbasePackage}/bin/eonbase
            if ${pkgs.gnugrep}/bin/grep -F '/libexec/eon/bin' ${eonbasePackage}/bin/eonbase; then
              exit 1
            elif test $? != 1; then
              exit 1
            fi
            ${pkgs.coreutils}/bin/touch "$out"
          '';
          # Newer than nixpkgs, for Linux proofs alone: compositors for bench-wayland, and an
          # Atuin with a PTY proxy (18.24.8) as the host's in managed-command-path.
          proofPkgs = import (builtins.fetchTarball {
            url = "https://github.com/NixOS/nixpkgs/archive/2786a2a72088ecf32aea5b3ec52099e6a7cff78f.tar.gz";
            sha256 = "sha256-f/VVvxf5RsQgWVhUtefoca5ktVg0DA2bnkMOcmSnozo=";
          }) { inherit system; config = { }; overlays = [ ]; };
          managedCommandPathCheck = import ./nix/managed-command-checks.nix {
            inherit pkgs eonPackage;
            proxyAtuin = proofPkgs.atuin;
          };
          recordDemo = kinestra.lib.${system}.mkRecorder {
            name = "record-eon-demo";
            recipe = ./demo/record.rs;
            runtimeInputs = [ pkgs.swaybg ];
            environment = {
              # Capture tools must load libraries from their pinned closure.
              LD_LIBRARY_PATH = "";
              EON_BIN = "${eonPackage}/bin/eon";
              EONBASE_BIN = "${eonbasePackage}/bin/eonbase";
              ZOXIDE_BIN = "${zoxidePackage}/bin/zoxide";
              EON_DEMO_PATH = lib.makeBinPath [ pkgs.coreutils pkgs.bash pkgs.git ];
            };
          };
          # The macOS proof harness (docs/DEVELOPMENT.md), a development tool
          # outside Eon's closure, built from the lab/ Cargo workspace.
          macProof = rustPlatform.buildRustPackage {
            pname = "mac-proof";
            inherit ((builtins.fromTOML (builtins.readFile ./lab/mac-proof/Cargo.toml)).package) version;
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [ ./lab ./orbit/crates/protocol ./eon/crates/eon-process ];
            };
            cargoRoot = "lab";
            buildAndTestSubdir = "lab";
            cargoLock.lockFile = ./lab/Cargo.lock;
            cargoBuildFlags = [
              "--package"
              "mac-proof"
            ];
            doCheck = false;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postFixup = ''
              wrapProgram "$out/bin/mac-proof" --prefix PATH : ${lib.makeBinPath [ pkgs.git pkgs.gnutar ]}
            '';
          };
          # vtebench at the revision of Orbit's earlier throughput tables; the
          # orbit suite runs only its benchmark scripts.
          vtebenchSource = pkgs.fetchFromGitHub {
            owner = "alacritty";
            repo = "vtebench";
            rev = "ead80032e57dee2e75f0b51f2ea67528647d9944";
            hash = "sha256-Ck+ObdRlLrKyMHGaBYuzIQnSwezs1mHpZLOJrM4hc3A=";
          };
          # The benchmark harness (docs/DEVELOPMENT.md), a development tool
          # outside Eon's closure. eon-test runs its tests. Its wrapper names
          # the release Orbit, vtebench's scripts and their tools, kitty's
          # kitten, and memory's supervisor, reference servers and isolation.
          benchTerminals = import ./nix/bench-terminals.nix { inherit pkgs venusFonts venusFontsConf; };
          benchPackage = buildWorkspacePackage {
            pname = "eon-bench";
            inherit ((builtins.fromTOML (builtins.readFile ./eon/tools/eon-bench/Cargo.toml)).package) version;
            src = packageSource [
              ./eon/tools/eon-bench
              ./orbit/crates/protocol
              ./eon/crates/eon-process
              ./eon/crates/eon-test-support
            ];
            cargoLock = workspaceCargoLock;
            cargoBuildFlags = [
              "--package"
              "eon-bench"
            ];
            # Results name the Eon commit the binary was built from.
            EON_BENCH_REVISION = self.rev or self.dirtyRev or "";
            doCheck = false;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            buildInputs = lib.optional pkgs.stdenv.isLinux pkgs.bash;
            postInstall = lib.optionalString pkgs.stdenv.isLinux ''
              install -Dm755 -t "$out/share/eon-bench/proof" ${./eon/tools/eon-bench/proof}/*.sh
            '';
            postFixup = ''
              wrapProgram "$out/bin/eon-bench" \
                --set-default EON_BENCH_ORBIT ${orbitPackage}/bin/${workspacePackages.orbit} \
                --set-default EON_BENCH_EONBASE ${eonbasePackage}/bin/.eonbase-wrapped \
                --set-default EON_BENCH_TMUX ${pkgs.tmux}/bin/tmux \
                --set-default EON_BENCH_ZELLIJ ${pkgs.zellij}/bin/zellij \
                ${lib.optionalString pkgs.stdenv.isLinux "--set-default EON_BENCH_BWRAP ${pkgs.bubblewrap}/bin/bwrap"} \
                ${lib.optionalString pkgs.stdenv.isLinux "--set-default EON_BENCH_DBUS_SESSION_CONFIG ${pkgs.dbus}/share/dbus-1/session.conf"} \
                --set-default EON_BENCH_VTEBENCH ${vtebenchSource}/benchmarks \
                --set-default EON_BENCH_VTEBENCH_PATH ${
                  lib.makeBinPath (
                    [
                      pkgs.bash
                      pkgs.coreutils
                      pkgs.ncurses
                    ]
                    ++ lib.optional pkgs.stdenv.isLinux pkgs.procps
                  )
                } \
                ${lib.optionalString pkgs.stdenv.isLinux ''
                  --prefix PATH : ${lib.makeBinPath [
                    pkgs.sway
                    pkgs.dbus
                    pkgs.coreutils
                    pkgs.grim
                    pkgs.git
                  ]} \
                  --set-default EON_BENCH_VULKAN ${venusVulkanDrivers.drivers}/share/vulkan/icd.d \
                  --set-default EON_BENCH_GBM ${pkgs.mesa}/lib/gbm \
                  --set-default EON_BENCH_DRI ${pkgs.mesa}/lib/dri \
                  --set-default EON_BENCH_EGL ${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json \
                  --set-default EON_BENCH_LAVAPIPE ${venusVulkanDrivers.drivers}/share/vulkan/icd.d/lvp_icd.x86_64.json \
                  --set-default EON_BENCH_FCITX5 ${pkgs.fcitx5}/bin/fcitx5 \
                  --set-default EON_BENCH_MAGICK ${pkgs.imagemagick}/bin/magick \
                  --set-default EON_BENCH_SH ${pkgs.runtimeShell} \
                  --set-default EON_BENCH_TAR ${pkgs.gnutar}/bin/tar \
                  --set-default EON_BENCH_ZSTD ${pkgs.zstd}/bin/zstd \
                  --set-default EON_BENCH_FAKE_CURL ${import ./nix/fake-curl.nix { inherit pkgs; }}/bin/eon-fake-curl \
                  ${lib.concatStringsSep " " (lib.mapAttrsToList (name: value: "--set-default ${name} ${lib.escapeShellArg value}") benchTerminals)} \
                ''} \
                --set-default EON_BENCH_KITTEN ${pkgs.kitty.kitten}/bin/kitten
            '';
          };
          installerPackage = import ./nix/installer.nix { inherit pkgs; };
          bundleRelink = import ./nix/bundle-relink.nix {
            inherit pkgs eonPackage wrapperArgs;
            venusDrivers = venusVulkanDrivers.drivers;
            inherit nvidiaIcdStager;
            installer = installerPackage;
            wrappers = [
              {
                program = "${eonPackage}/bin/eon";
                environment = eonEnvironment eonComponents eonHelix "${eonPackage}";
                # Bash's ncurses for terminal types other than Orbit's.
                relocated.prefix.TERMINFO_DIRS = [ "${pkgs.ncurses}/share/terminfo" ];
                relocated.set.EON_INSTALLER = "${installerPackage}/bin/eon-install";
              }
              {
                program = "${venusPackage}/bin/eon-venus";
                environment = venusEnvironment;
                # libxkbcommon's keymap and Compose data.
                relocated.setDefault = {
                  XKB_CONFIG_ROOT = "${pkgs.xkeyboard_config}/etc/X11/xkb";
                  XLOCALEDIR = "${pkgs.libx11}/share/X11/locale";
                };
                # The host's GPU driver shares Venus's gcc runtime, so both come from the host.
                hostRuntime = true;
              }
              {
                program = "${codexbarPackage}/bin/CodexBarCLI";
                environment = codexbarEnvironment;
              }
            ];
            fallbacks = eonHelix.bundleFallbacks;
          };
          noticeTool = buildWorkspacePackage {
            pname = "archive-notices";
            version = "0.1.0";
            src = packageSource [ ./eon/tools/archive-notices ];
            cargoLock = workspaceCargoLock;
            cargoBuildFlags = [ "--package" "archive-notices" ];
            doCheck = false;
          };
          archiveNotices = import ./nix/notices/inputs.nix {
            inherit pkgs manifest noticeTool bundleRelink helix yazi ghostty ghosttyDeps bend anima
            zig rustToolchain system githubSource codexbarIdentity
            animaIdentity helixIdentity venusFonts venusRuntimeLibraries
            venusFontsConf filesPopupConfig eonRust eonPackage orbitPackage venusPackage
            installerPackage
            animaPackage nushellPackage bashPackage starshipPackage zoxidePackage fzfPackage
            carapacePackage helixPackage yaziPackage lazygitPackage codexbarPackage;
            atuinPackage = pinnedAtuinPackage;
            nixpkgsSource = nixpkgs;
          };
          archiveSource = import ./nix/notices/source.nix {
            inherit pkgs;
            tool = noticeTool;
            notices = archiveNotices.notices;
            version = eonPackage.version;
          };
          br = pkgs.runCommand "br-0.7.2" { } ''
            mkdir -p "$out/bin" "$out/share/licenses/br"
            ${pkgs.gnutar}/bin/tar -xzf ${pkgs.fetchurl {
              x86_64-linux = {
                url = "https://github.com/Dicklesworthstone/beads_rust/releases/download/v0.7.2/br-0.7.2-linux_musl_amd64.tar.gz";
                hash = "sha256-v6GvOaScpcGuj8ehPqOg05Y6qkuJEtcebDKVhHwJ12w=";
              };
              aarch64-darwin = {
                url = "https://github.com/Dicklesworthstone/beads_rust/releases/download/v0.7.2/br-0.7.2-darwin_arm64.tar.gz";
                hash = "sha256-kRcQATgRb7P2nUWxBMe0UJlx4s44+8xQGDHcg9AqE8Y=";
              };
            }.${system}} -C "$out/bin" br LICENSE
            mv "$out/bin/LICENSE" "$out/share/licenses/br/LICENSE"
          '';
          bv = pkgs.runCommand "bv-0.25.2" { } ''
            mkdir -p "$out/bin" "$out/share/licenses/bv"
            ${pkgs.gnutar}/bin/tar -xzf ${pkgs.fetchurl {
              x86_64-linux = {
                url = "https://github.com/Dicklesworthstone/beads_viewer/releases/download/v0.25.2/bv_0.25.2_linux_amd64.tar.gz";
                hash = "sha256-TCaQh696Dd72glYJy0zffbAWNiTSbXsCAww4wmCx4Zk=";
              };
              aarch64-darwin = {
                url = "https://github.com/Dicklesworthstone/beads_viewer/releases/download/v0.25.2/bv_0.25.2_darwin_arm64.tar.gz";
                hash = "sha256-jOuVH2WKdR92qzCzPt9p2xetvFPAtpptnCdAmT/TKlg=";
              };
            }.${system}} -C "$out/bin" bv LICENSE
            mv "$out/bin/LICENSE" "$out/share/licenses/bv/LICENSE"
          '';
          darwinCrossTools = zigExe: {
            cc = pkgs.writeShellScript "eon-darwin-cc" ''
              # cc-rs adds -arch and --target=, which conflict with Zig's -target.
              args=()
              while (( $# )); do
                case "$1" in
                  -arch)
                    if (( $# < 2 )) || [[ -z $2 || $2 == -* ]]; then
                      echo 'eon-darwin-cc: -arch needs an architecture' >&2
                      exit 2
                    fi
                    shift 2
                    ;;
                  --target=*) shift ;;
                  --) break ;;
                  *) args+=("$1"); shift ;;
                esac
              done
              if [[ -n ''${OUT_DIR:-} ]]; then
                export ZIG_GLOBAL_CACHE_DIR="''${ZIG_GLOBAL_CACHE_DIR:-$OUT_DIR/zig-global-cache}"
                export ZIG_LOCAL_CACHE_DIR="''${ZIG_LOCAL_CACHE_DIR:-$OUT_DIR/zig-cache}"
              fi
              exec ${zigExe} cc -target aarch64-macos "''${args[@]}" "$@"
            '';
            ar = pkgs.writeShellScript "eon-darwin-ar" ''exec ${zigExe} ar "$@"'';
          };
          darwinClippy = crossTools: pkgs.writeShellApplication {
            name = "eon-darwin-clippy";
            text = ''
              workspace=(--workspace); quiet=(-q)
              [ "''${EON_TEST_VERBOSE:-0}" != 1 ] || quiet=()
              for arg in "$@"; do
                case "$arg" in
                  --package|--package=*|--workspace|--all|--manifest-path|--manifest-path=*) workspace=() ;;
                  --quiet|--verbose) quiet=() ;;
                  --) echo 'eon-darwin-clippy: pass Cargo options without --' >&2; exit 2 ;;
                  -[!-]*)
                    f=''${arg#-}; pre=''${f%%[pFjZ]*}
                    case "$pre" in *[vq]*) quiet=() ;; esac
                    case ''${f#"$pre"} in p*) workspace=() ;; esac ;;
                esac
              done
              clippy=(cargo clippy --locked --target ${darwinRustTarget} --all-targets "''${quiet[@]}")
              warnings=(-- -D warnings)
              ${lib.optionalString (crossTools != null) ''
                : "''${CC_aarch64_apple_darwin:=${crossTools.cc}}"
                : "''${AR_aarch64_apple_darwin:=${crossTools.ar}}"
                export CC_aarch64_apple_darwin AR_aarch64_apple_darwin
              ''}
              exec "''${clippy[@]}" "''${workspace[@]}" "$@" "''${warnings[@]}"
            '';
          };
          darwinClippyWrappersCheck = let
            fake = pkgs.writeShellScriptBin "cargo" ''
              printf '%s\0' "''${CC_aarch64_apple_darwin-unset}" "''${AR_aarch64_apple_darwin-unset}" "$@"
              [[ " $* " != *" ''${FAIL:-never} "* ]] || exit 17
            '';
            tools = darwinCrossTools "${fake}/bin/cargo";
          in pkgs.runCommand "eon-darwin-clippy-wrappers" { nativeBuildInputs = [ fake ]; } ''
            check() {
              local status=0
              "''${@:2}" </dev/null >"$out" || status=$?
              test "$status" = "$1" && cmp - "$out"
            }
            invocation() { printf '%s\0' "$1" "$2" clippy --locked --target aarch64-apple-darwin --all-targets "''${@:3}" -- -D warnings; }
            for variant in "${darwinClippy tools}/bin/eon-darwin-clippy ${tools.cc} ${tools.ar}" "${darwinClippy null}/bin/eon-darwin-clippy unset unset"; do
              read -r gate cc ar <<< "$variant"
              invocation "$cc" "$ar" -q --workspace | check 0 "$gate"
              invocation "$cc" "$ar" --workspace | check 0 env EON_TEST_VERBOSE=1 "$gate"
              for flag in -v -rv -rq; do invocation "$cc" "$ar" --workspace "$flag" | check 0 "$gate" "$flag"; done
              invocation "$cc" "$ar" -q -pvenus | check 0 "$gate" -pvenus
              invocation "$cc" "$ar" -q --workspace | check 17 env FAIL=--workspace "$gate"
              check 2 "$gate" -- </dev/null
              invocation cc "$ar" -q --manifest-path lab/Cargo.toml | check 0 env CC_aarch64_apple_darwin=cc "$gate" --manifest-path lab/Cargo.toml
            done
            printf '%s\0' unset unset cc -target aarch64-macos | check 0 ${tools.cc}
            printf '%s\0' unset unset cc -target aarch64-macos -mmacosx-version-min=11 -I 'a b' "" -- -arch | check 0 ${tools.cc} -arch arm64 --target=x -mmacosx-version-min=11 -I 'a b' -arch arm64 --target=y "" -- -arch
            printf '%s\0' unset unset ar cq 'archive name.a' a.o | check 0 ${tools.ar} cq 'archive name.a' a.o
            for operand in "" -c; do check 2 ${tools.cc} -arch "$operand" </dev/null; done
            check 2 ${tools.cc} -arch </dev/null
          '';
          eonTest = import ./nix/test-sandbox.nix { inherit pkgs rustToolchain r9BaselineCli r9CompatFilter; };
        in
        {
          # The installer, the manual bundle, the release files, the demo recorder
          # and the bundle checks are Linux's; Darwin has none of them.
          packages.${system} = {
            default = lib.makeOverridable
              (composition: requireProductVersion (eonWith composition).eonProduct)
              { atuinPackage = pinnedAtuinPackage; };
            no-helix = lib.makeOverridable
              (composition: requireProductVersion (eonWith composition).eonNoHelixProduct)
              { atuinPackage = pinnedAtuinPackage; };
            eonbase = eonbasePackage;
            orbit = orbitStandalone;
            bench = benchPackage;
            mac-proof = macProof;
            helix-grammar-sources = helix.packages.${system}.grammar-sources;
            helix-full-grammars = helixFullPackage;
          } // lib.optionalAttrs pkgs.stdenv.isLinux rec {
            bench-wayland = let
              # proofPkgs' Aquamarine 0.16 acknowledges the initial configure before presenting.
              sway = pkgs.sway-unwrapped.overrideAttrs (old: {
                pname = "sway-xdg6-proof";
                postPatch = (old.postPatch or "") + ''
                  substituteInPlace sway/server.c --replace-fail \
                    '#define SWAY_XDG_SHELL_VERSION 5' '#define SWAY_XDG_SHELL_VERSION 6'
                '';
              });
            in pkgs.runCommand "eon-bench-wayland" {
              nativeBuildInputs = [ pkgs.makeWrapper ];
              meta.mainProgram = "eon-bench";
            } ''
              mkdir -p "$out/bin"
              makeWrapper ${benchPackage}/bin/eon-bench "$out/bin/eon-bench" \
                --set EON_BENCH_SWAY_XDG6 ${sway}/bin/sway \
                --set EON_BENCH_HYPRLAND ${proofPkgs.hyprland}/bin/Hyprland \
                --set EON_BENCH_HYPRCTL ${proofPkgs.hyprland}/bin/hyprctl \
                --set EON_BENCH_HYPRLAND_EGL ${proofPkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json \
                --set EON_BENCH_HYPRLAND_GBM ${proofPkgs.mesa}/lib/gbm \
                --set EON_BENCH_HYPRLAND_DRI ${proofPkgs.mesa}/lib/dri
            '';
            installer = installerPackage;
            manual-bundle = import ./nix/linux-bundle.nix {
              inherit pkgs eonPackage eonProduct installer;
              relink = bundleRelink;
              manifestFile = ./components/eon-v5.json;
              lockFile = ./flake.lock;
              notices = archiveNotices.notices;
              accelerandoCheck = accelerandoArchiveCheck;
            };
            release = import ./nix/release.nix {
              inherit pkgs installer;
              bundle = manual-bundle;
              noticeCheck = archiveNotices.check;
              source = archiveSource.archive;
              sourceCheck = archiveSource.check;
            };
            archive-notices = archiveNotices.notices;
            archive-notice-inputs = archiveNotices.input;
            archive-notice-check = archiveNotices.check;
            archive-source = archiveSource.archive;
            archive-source-check = archiveSource.check;
            archive-accelerando-check = accelerandoArchiveCheck;
          };
          apps.${system} = {
            default = {
              type = "app";
              program = "${eonPackage}/bin/eon";
            };
            eonbase = {
              type = "app";
              program = "${eonbasePackage}/bin/eonbase";
            };
            bench = {
              type = "app";
              program = "${benchPackage}/bin/eon-bench";
            };
            mac-proof = {
              type = "app";
              program = "${pkgs.writeShellScript "mac-proof" ''
                export MAC_PROOF_SOURCE=${self}
                export MAC_PROOF_REV=${self.rev or "dirty"}
                exec ${macProof}/bin/mac-proof "$@"
              ''}";
            };
          } // lib.optionalAttrs pkgs.stdenv.isLinux {
            record-demo = {
              type = "app";
              program = "${recordDemo}/bin/record-eon-demo";
            };
          };
          checks.${system} = {
            default = if pkgs.stdenv.isLinux then eonProduct else eonPackage;
            venus-rune-graph = venusRuneGraphCheck;
            source-receipt = eonProduct;
            macos-app = macosApp;
            accelerando = accelerandoPackageCheck eonPackage;
            helix-grammars = helix.checks.${system}.codeberg_grammars;
            helix-runtime-grammars = import ./nix/helix-runtime-grammar-check.nix {
              inherit pkgs helix helixPackage helixFullPackage eonPackage defaultGrammars;
            };
            eonbase-closure = eonbaseClosureCheck;
            no-helix-closure = noHelixClosureCheck;
            managed-command-path = managedCommandPathCheck;
            # EON-C37: the stable v0.2.0 Nix outputs fail evaluation when dropped or renamed.
            compat-v0-2-0 = let
              pinned = (builtins.fromTOML (builtins.readFile
                ./runtime/crates/eon-runtime/testdata/compat/v0.2.0.toml)).nix;
              outputs = { packages = self.packages.${system}; apps = self.apps.${system}; };
              holds = path: want: let x = lib.attrByPath (lib.splitString "." path) null outputs; in
                x != null && (if want ? name
                  then (x.meta.mainProgram or null) == want.program && lib.getName x == want.name
                  else (x.type or null) == "app"
                    && (x.program or null) == "${eonPackage}/bin/${want.program}");
              broken = lib.attrNames (lib.filterAttrs (path: want: !holds path want) pinned);
            in assert lib.assertMsg (broken == [ ])
              "EON-C37 v0.2.0 Nix outputs changed: ${toString broken}";
              pkgs.runCommand "eon-compat-v0-2-0" { } "touch $out";
            # docs/UNSAFE.md's policy over the source for every platform.
            unsafe-policy = unsafePolicyCheck;
            # Workflows and shell scripts, and the release pin script (pull request checks).
            lint = lintCheck;
            darwin-clippy-wrappers = darwinClippyWrappersCheck;
            eon-test-stress = eonTest.passthru.stressCheck;
            pin-latest-release = pinLatestReleaseCheck;
            # `cargo fmt --all --check` over the root and `lab/` workspaces (pull request checks).
            fmt = pkgs.runCommand "eon-fmt" { nativeBuildInputs = [ rustToolchain ]; } ''
              cd ${lib.fileset.toSource {
                root = ./.;
                fileset = lib.fileset.fileFilter (file: file.hasExt "rs"
                  || lib.elem file.name [ "Cargo.toml" "rustfmt.toml" ".rustfmt.toml" ]) ./.;
              }}
              xargs -n 1 cargo fmt --all --check --manifest-path <<< "Cargo.toml lab/Cargo.toml"
              touch "$out"
            '';
            # The pair's quick search plugin behavior against a slow stand-in fzf (EON-C18),
            # its marker removed before fzf starts and after it ends, and a pick or Esc
            # reported while Yazi is still hidden. Packaged keymap freedom against
            # pair::LEAVE_KEY runs in eon-runtime's tests (eon-tests and Darwin workspace-tests).
            quick-search-guard = pkgs.runCommand "eon-quick-search-guard" {
              nativeBuildInputs = [ pkgs.lua5_4 ];
            } ''
              lua ${./nix/quick-search-guard.lua} \
                ${filesPopupConfig}/plugins/quick-search.yazi/main.lua "$TMPDIR/terminal-2.quick"
              touch "$out"
            '';
          } // lib.optionalAttrs pkgs.stdenv.isLinux {
            eon-update-launch-environment = updateLaunchEnvironmentCheck;
            eon-tests = eonTests;
            venus-vulkan-drivers = import ./nix/venus-vulkan-drivers-check.nix { inherit pkgs venusVulkanDrivers venusPackage nvidiaIcdStager; };
            eon-r9-compat = eonR9Compat;
            bundle-relink = bundleRelink.tree;
            bundle-launch = bundleRelink.launch;
          } // orbitChecks;
          devShells.${system} = {
            default = pkgs.mkShell ({
              packages = [
                devRustToolchain
                pkgs.git
                pkgs.ncurses
                pkgs.pkg-config
                pkgs.bun
                eonTest
                (darwinClippy (if pkgs.stdenv.isLinux then darwinCrossTools "${zig}/bin/zig" else null))
                # Runtime tests paste printed commands into Eon's Nushell.
                nushellPackage
                br
                bv
              ];
              buildInputs = venusBuildInputs ++ [ libghosttyVt ];
              inherit (bendBuildEnv) BEND_SOURCE_DIR BEND_BUN BEND_CLANG BEND_NO_TELEMETRY;
              CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
              # In nix develop, $out is $PWD/outputs/out, so stdenv's self-rpath puts a
              # writable checkout path first in RUNPATH and breaks cross-worktree caching.
              NIX_NO_SELF_RPATH = "1";
            } // venusFontEnvironment // venusTestEnvironment // quickSearchTestEnvironment);
            # An outside embedder's shell: the installed server beside Orbit's native
            # build inputs (ORB-C19).
            orbit = pkgs.mkShell ({
              packages = [
                devRustToolchain
                pkgs.pkg-config
                pkgs.bun
                orbitStandalone
              ];
              buildInputs = [ libghosttyVt ];
              NIX_NO_SELF_RPATH = "1"; # As in the default shell.
            } // bendBuildEnv);
          };
        };
    in
    lib.foldl' lib.recursiveUpdate { } (map perSystem manifest.product.targets);
}
