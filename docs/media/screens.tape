# Renders the README dashboard screenshots with vhs.
# The _screens.gif output is temporary; scripts/record-media.sh deletes it.

Output docs/media/_screens.gif

Source docs/media/common.tape

Type "orion tui --demo --theme dark --no-motion"
Enter
Sleep 3s
Screenshot docs/media/orion-dashboard-dark.png
Type "q"
Sleep 1s

Type "clear"
Enter
Sleep 1s

Type "orion tui --demo --theme light --no-motion"
Enter
Sleep 3s
Screenshot docs/media/orion-dashboard-light.png
Type "q"
Sleep 1s
