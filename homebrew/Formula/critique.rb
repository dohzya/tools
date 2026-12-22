class Critique < Formula
  desc "Markdown review syntax scanner and helper CLI"
  homepage "https://github.com/dohzya/tools"
  # Prebuilt binaries only. macOS: arm64 only; the depends_on stops Intel Macs
  # with an explicit message (with no URL for them, brew would only say
  # "formula requires at least a URL"). scripts/update-homebrew-tap.sh rewrites
  # the version, the URLs and the sha256 (placeholders before the first
  # release).
  url "https://github.com/dohzya/tools/releases/download/critique-v0.5.1/critique-darwin-arm64"
  version "0.5.1"
  sha256 "a7108d519a2f78dd0962f20f60d627154b7212513d401cc89d957054d0a5a2a9" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/critique-v0.5.1/critique-linux-arm64"
      sha256 "51cd55b05ba8b0b3c0cbcc1d048b7cadfd5d7eee3cba64376b58417486165a70" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/critique-v0.5.1/critique-linux-x86_64"
      sha256 "5aed27e83b1991bc2aecb528bc87565650c9afd302b0383e18fba9ada570f481" # linux-x86_64
    end
  end

  def install
    bin.install File.basename(stable.url) => "critique"
    # The download keeps the mode of brew's cache (not executable) until the
    # cleaner runs after install: make it executable to generate completions.
    chmod 0555, bin/"critique"
    generate_completions_from_executable(bin/"critique", "completions")
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/critique --version")
  end
end
