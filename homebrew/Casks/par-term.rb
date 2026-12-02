cask "par-term" do
  arch arm: "aarch64", intel: "x86_64"

  version "0.59.0"
  sha256 arm:   "aebd4158b9704f646da7afc9c2d869d6cfdbebe1f26bee85784837c43a7c57b8",
         intel: "94369e3a33afcb07f9b55b0ade2734520e525f52d1af224b9937bac2ec6128b3"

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
