# Lab protocol: sweet-spot (LAB-SWEET-1)

1. Close the game. Copy your real Fortnite settings file (Windows Explorer:
   `%LOCALAPPDATA%\FortniteGame\Saved\Config\WindowsClient\GameUserSettings.ini`
   is the commonly reported location; confirm it exists on your PC, since
   this path is not verified by Torque) and paste its full contents.
2. Tell us which in-game setting you changed between two copies: change ONE
   graphics setting in game (e.g. Shadows Epic -> Off), close the game, copy the
   file again, and paste the second copy.
3. From the diff, the key/section/allowed values are derived and entered in
   `features/sweet-spot/fortnite.pack.json` as `verified` with provenance
   `owner_supplied`. Only then can Sweet Spot touch Fortnite settings.
4. Per-setting cost then comes from A/B Proof runs (P3) on your PC.
