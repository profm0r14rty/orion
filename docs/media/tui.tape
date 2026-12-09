# Renders docs/media/orion-tui.gif with vhs (https://github.com/charmbracelet/vhs).
# 1400x800, dark theme, showing the splash, row movement, tabs, themes and help.

Output docs/media/orion-tui.gif

Set Shell "bash"
Set Theme "Dracula"
Set FontSize 16
Set Width 1400
Set Height 800
Set Padding 20
Set TypingSpeed 60ms
Set PlaybackSpeed 1

Type "orion tui --demo"
Enter
Sleep 4s

Type "j"
Type "j"
Enter
Sleep 1s

Tab
Sleep 500ms
Tab
Sleep 1s

Type "t"
Sleep 1s

Type "?"
Sleep 2s

Escape
Sleep 500ms

Type "q"
Sleep 1s
