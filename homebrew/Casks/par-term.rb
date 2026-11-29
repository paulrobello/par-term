cask "par-term" do
  arch arm: "aarch64", intel: "x86_64"

  version "0.58.0"
  sha256 arm:   "44d56bd7d5e225da2b371ec97ae08206b2c3e7e032383bc7c568f4c290624d31",
         intel: "f4c9d7698606db577fdbe03b8467f03636adc515f5704ff9d24c4764335c6729"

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
