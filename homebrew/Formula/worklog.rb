class Worklog < Formula
  desc "Track work progress during development sessions"
  homepage "https://github.com/dohzya/tools"
  # Prebuilt binaries only. macOS: arm64 only; the depends_on stops Intel Macs
  # with an explicit message (with no URL for them, brew would only say
  # "formula requires at least a URL"). scripts/update-homebrew-tap.sh rewrites
  # the version, the URLs and the sha256 (placeholders before the first
  # release).
  url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.1/worklog-darwin-arm64"
  version "0.22.1"
  sha256 "93a9ad17c364a2fc9e70e0cb5cfa86f6f553a18d70f9868e2dfea528c52176ec" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.1/worklog-linux-arm64"
      sha256 "c8a2a7ea3851db3eba0c4c8462fb81f7245a7df8574fbff69f472d97bb23a9e3" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.1/worklog-linux-x86_64"
      sha256 "da7a4c2fd8ba119a5479a8b519d5e76df4f8ad6a441782abc16a17fe68a32969" # linux-x86_64
    end
  end

  conflicts_with "wl", because: "wl is the former Deno build of worklog"

  def install
    bin.install File.basename(stable.url) => "worklog"
    bin.install_symlink "worklog" => "wl"
    # The download keeps the mode of brew's cache (not executable) until the
    # cleaner runs after install: make it executable to generate completions.
    chmod 0555, bin/"worklog"
    generate_completions_from_executable(bin/"worklog", "completions")
    # bash-completion and fish load a script by the command name typed; zsh
    # reads both names from its #compdef line.
    bash_completion.install_symlink "worklog" => "wl"
    fish_completion.install_symlink "worklog.fish" => "wl.fish"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/worklog --version")
  end
end
