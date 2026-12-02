# SPDX-License-Identifier: GPL-3.0-or-later
{
  description = "Gimbal Installer, the graphical installer for Gimbal OS";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs = { self, nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      inherit (pkgs) lib;

      gimbal-installer = pkgs.rustPlatform.buildRustPackage {
        pname = "gimbal-installer";
        version = (lib.importTOML ./Cargo.toml).workspace.package.version;
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./crates ./packaging ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        cargoBuildFlags = [ "-p" "gi-ui" ];
        nativeBuildInputs = [ pkgs.pkg-config pkgs.wrapGAppsHook4 ];
        buildInputs = [ pkgs.glib pkgs.gtk4 pkgs.libadwaita ];
        # The UI tests need a display; scripts/check.sh runs them.
        doCheck = false;
        postInstall = ''
          install -Dm644 packaging/io.github.kcanady21.GimbalInstaller.desktop \
            "$out/share/applications/io.github.kcanady21.GimbalInstaller.desktop"
        '';
        meta = {
          description = "Graphical installer for Gimbal OS";
          homepage = "https://github.com/Kcanady21/gimbal-installer";
          license = lib.licenses.gpl3Plus;
          mainProgram = "gimbal-installer";
          platforms = [ system ];
        };
      };
    in
    {
      packages.${system} = {
        inherit gimbal-installer;
        default = gimbal-installer;
      };
      nixosModules.default = import ./nix/gimbal-installer.nix { gimbalInstaller = gimbal-installer; };
    };
}
