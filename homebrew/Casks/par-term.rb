cask "par-term" do
  arch arm: "aarch64", intel: "x86_64"

  version "0.61.0"
  sha256 arm:   "8091b228a94f686b31c071ea3f3e91bf57d1447759036bf380dfc8124991d7d1",
         intel: "50ee9dffe61dd99b6a62d614a82c53f912ed92295deeee6dcf48171749168064"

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
