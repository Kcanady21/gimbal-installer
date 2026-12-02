# SPDX-License-Identifier: GPL-3.0-or-later
# NixOS module for Gimbal Installer, used by gimbal-nix's live USB
# (installer/live.nix). It installs the app and lets the live user run
# `gimbal-install` through pkexec without a password, so the app can probe
# the disks and install. Only on the live USB: nothing there is the user's
# yet, and the user has no password to type.
{ gimbalInstaller }:
{ config, lib, ... }:
let
  cfg = config.programs.gimbal-installer;
in
{
  options.programs.gimbal-installer = {
    enable = lib.mkEnableOption "Gimbal Installer";

    package = lib.mkOption {
      type = lib.types.package;
      default = gimbalInstaller;
      defaultText = "gimbal-installer.packages.x86_64-linux.default";
      description = "The Gimbal Installer package.";
    };

    liveUser = lib.mkOption {
      type = lib.types.str;
      description = "The live session's user, who may run the installer as root.";
    };

    installCommand = lib.mkOption {
      type = lib.types.str;
      description = ''
        The full path of gimbal-install, as pkexec reports it to polkit.
        Only this program is allowed, and only for liveUser.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];
    security.polkit.enable = true;
    security.polkit.extraConfig = ''
      // Gimbal Installer: the live user runs gimbal-install as root without a
      // password (pkexec's action), and nothing else. No local/active check:
      // the autostarted app runs as a user service outside the login session,
      // and the live user has passwordless sudo anyway.
      polkit.addRule(function(action, subject) {
        if (action.id == "org.freedesktop.policykit.exec" &&
            subject.user == ${builtins.toJSON cfg.liveUser} &&
            action.lookup("program") == ${builtins.toJSON cfg.installCommand}) {
          return polkit.Result.YES;
        }
      });
    '';
  };
}
