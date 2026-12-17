{
  description = "Hifz Android development";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  outputs = { nixpkgs, ... }: {
    devShells = nixpkgs.lib.genAttrs [ "aarch64-darwin" "x86_64-linux" ] (system:
      let
        pkgs = import nixpkgs {
          inherit system;
          config = { allowUnfree = true; android_sdk.accept_license = true; };
        };
        sdk = (pkgs.androidenv.composeAndroidPackages {
          platformVersions = [ "36" ];
          buildToolsVersions = [ "35.0.0" ];
          includeNDK = true;
          ndkVersions = [ "28.2.13676358" ];
        }).androidsdk;
      in {
        default = pkgs.mkShell {
          packages = [ pkgs.jdk17 pkgs.rustup pkgs.cargo-ndk pkgs.android-tools ];
          ANDROID_HOME = "${sdk}/libexec/android-sdk";
          ANDROID_NDK_HOME = "${sdk}/libexec/android-sdk/ndk/28.2.13676358";
          JAVA_HOME = pkgs.jdk17.home;
        };
      });
  };
}
