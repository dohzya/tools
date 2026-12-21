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
  sha256 "e97ca0c9c224b50157e2880acd551b537856e4eefb21dd57f3a396601fbb5c58" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/recap-v0.6.0/recap-linux-arm64"
      sha256 "b8ba7b262aa16855ef61015f1c9663a5792b482c47721a8f4af48c17e8e2e23d" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/recap-v0.6.0/recap-linux-x86_64"
      sha256 "eac094eb0c4b998de758843d48db3c713ca180b08601fbe70be6ad94d87cbfe4" # linux-x86_64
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
