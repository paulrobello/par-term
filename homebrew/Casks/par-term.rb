cask "par-term" do
  arch arm: "aarch64", intel: "x86_64"

  version "0.60.0"
  sha256 arm:   "c16579329ab56bc7b740bfcb8f47271e67ac121f4acc93b0aa1d1c886d611bce",
         intel: "909d3d9def3a0922993eb66914a095fdc77288fd4c669f49ab35175afc005408"

  url "https://github.com/paulrobello/par-term/releases/download/v#{version}/par-term-macos-#{arch}.zip"
  name "par-term"
  desc "Cross-platform GPU-accelerated terminal emulator with inline graphics support"
  homepage "https://github.com/paulrobello/par-term"

  depends_on macos: ">= :catalina"

  livecheck do
    url :homepage
    strategy :github_latest
  end

  app "par-term.app"

  zap trash: [
    "~/Library/Application Support/par-term",
    "~/Library/Preferences/com.paulrobello.par-term.plist",
    "~/Library/Saved Application State/com.paulrobello.par-term.savedState",
    "~/.config/par-term",
  ]
end
