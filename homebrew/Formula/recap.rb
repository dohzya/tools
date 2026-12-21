class Recap < Formula
  desc "Configurable project status dashboard for AI assistants"
  homepage "https://github.com/dohzya/tools"
  # Prebuilt binaries only. macOS: arm64 only; the depends_on stops Intel Macs
  # with an explicit message (with no URL for them, brew would only say
  # "formula requires at least a URL"). scripts/update-homebrew-tap.sh rewrites
  # the version, the URLs and the sha256 (placeholders before the first
  # release).
  url "https://github.com/dohzya/tools/releases/download/recap-v0.6.0/recap-darwin-arm64"
  version "0.6.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/recap-v0.6.0/recap-linux-arm64"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/recap-v0.6.0/recap-linux-x86_64"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000" # linux-x86_64
    end
  end

  def install
    bin.install File.basename(stable.url) => "recap"
    # The download keeps the mode of brew's cache (not executable) until the
    # cleaner runs after install: make it executable to generate completions.
    chmod 0555, bin/"recap"
    generate_completions_from_executable(bin/"recap", "completions")
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/recap --version")
  end
end
