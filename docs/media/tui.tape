# Renders docs/media/orion-tui.gif with vhs (https://github.com/charmbracelet/vhs).
# Settings and the release-binary PATH setup live in common.tape.

Output docs/media/orion-tui.gif

Source docs/media/common.tape

Type "orion tui --demo"
Enter
Sleep 5s

Type "j"
Type "j"
Enter
Sleep 1.5s

Tab
Sleep 1s
Tab
Sleep 1s

Type "t"
Sleep 1.5s
Type "t"
Sleep 1.5s

Type "?"
Sleep 2s

Escape
Sleep 500ms

Type "4"
Sleep 500ms
Right
Sleep 300ms
Right
Sleep 2s

Sleep 3s
