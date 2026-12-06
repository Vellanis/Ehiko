class Ehiko < Formula
  desc "Private, anonymous version control: encrypted code, nameless reviews, team rules"
  homepage "https://github.com/Vellanis/Ehiko"
  version "0.1.0"
  license "AGPL-3.0-only"

  on_macos do
    on_arm do
      url "https://github.com/Vellanis/Ehiko/releases/download/v0.1.0/ehiko-macos-aarch64"
      sha256 "REPLACE_WITH_SHA256_FROM_SHA256SUMS"
    end
    on_intel do
      url "https://github.com/Vellanis/Ehiko/releases/download/v0.1.0/ehiko-macos-x86_64"
      sha256 "REPLACE_WITH_SHA256_FROM_SHA256SUMS"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/Vellanis/Ehiko/releases/download/v0.1.0/ehiko-linux-x86_64"
      sha256 "REPLACE_WITH_SHA256_FROM_SHA256SUMS"
    end
    on_arm do
      url "https://github.com/Vellanis/Ehiko/releases/download/v0.1.0/ehiko-linux-aarch64"
      sha256 "REPLACE_WITH_SHA256_FROM_SHA256SUMS"
    end
  end

  def install
    bin.install Dir["ehiko-*"].first => "ehiko"
  end

  test do
    assert_match "ehiko", shell_output("#{bin}/ehiko version")
  end
end
