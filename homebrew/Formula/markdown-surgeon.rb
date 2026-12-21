class MarkdownSurgeon < Formula
  desc "Inspect and edit Markdown files section by section"
  homepage "https://github.com/dohzya/tools"
  # Prebuilt binaries only. macOS: arm64 only; the depends_on stops Intel Macs
  # with an explicit message (with no URL for them, brew would only say
  # "formula requires at least a URL"). scripts/update-homebrew-tap.sh rewrites
  # the version, the URLs and the sha256 (placeholders before the first
  # release).
  url "https://github.com/dohzya/tools/releases/download/markdown-surgeon-v0.11.0/markdown-surgeon-darwin-arm64"
  version "0.11.0"
  sha256 "5521bc2066810a491a2cff530869ccf4b3d0ba6c2b1e00b78e846846de2ac6d7" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/markdown-surgeon-v0.11.0/markdown-surgeon-linux-arm64"
      sha256 "7b5e84103a023c2bd83e02d4db9523431c95b58028854ade3d0c4756e78dd7c6" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/markdown-surgeon-v0.11.0/markdown-surgeon-linux-x86_64"
      sha256 "a0a9c724fe30a52b7cf593cb380b9bcfc9a33dad99580d37712550cd2a73660a" # linux-x86_64
    end
  end

  conflicts_with "md", because: "md is the former Deno build of markdown-surgeon"

  def install
    bin.install File.basename(stable.url) => "markdown-surgeon"
    bin.install_symlink "markdown-surgeon" => "md"
    # The download keeps the mode of brew's cache (not executable) until the
    # cleaner runs after install: make it executable to generate completions.
    chmod 0555, bin/"markdown-surgeon"
    generate_completions_from_executable(bin/"markdown-surgeon", "completions")
    # bash-completion and fish load a script by the command name typed; zsh
    # reads both names from its #compdef line.
    bash_completion.install_symlink "markdown-surgeon" => "md"
    fish_completion.install_symlink "markdown-surgeon.fish" => "md.fish"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/markdown-surgeon --version")
  end
end
