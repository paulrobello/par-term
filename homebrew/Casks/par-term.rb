cask "par-term" do
  arch arm: "aarch64", intel: "x86_64"

  version "0.60.1"
  sha256 arm:   "1b889bab1341cc5bb4f1f969f3bf430d2487c5f2bacbb0a2dda8cfc28838f9ee",
         intel: "dd1b376f98c01ea687c59d872e3e135dd26d67ce5afb4a6ed7a83e44b102027e"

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
