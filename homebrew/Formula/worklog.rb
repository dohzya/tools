class Worklog < Formula
  desc "Track work progress during development sessions"
  homepage "https://github.com/dohzya/tools"
  # Prebuilt binaries only. macOS: arm64 only; the depends_on stops Intel Macs
  # with an explicit message (with no URL for them, brew would only say
  # "formula requires at least a URL"). scripts/update-homebrew-tap.sh rewrites
  # the version, the URLs and the sha256 (placeholders before the first
  # release).
  url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.0/worklog-darwin-arm64"
  version "0.22.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # darwin-arm64
  license "MIT"

  on_macos do
    depends_on arch: :arm64
  end

  on_linux do
    on_arm do
      url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.0/worklog-linux-arm64"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000" # linux-arm64
    end
    on_intel do
      url "https://github.com/dohzya/tools/releases/download/worklog-v0.22.0/worklog-linux-x86_64"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000" # linux-x86_64
    end
  end

  conflicts_with "wl", because: "wl is the former Deno build of worklog"

  def install
    bin.install File.basename(stable.url) => "worklog"
    bin.install_symlink "worklog" => "wl"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/worklog --version")
  end
end
