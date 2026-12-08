# Renders docs/media/orion-tour.gif with vhs (https://github.com/charmbracelet/vhs).
# 100 columns at a 20px font; dark theme, 1200px wide.

Output docs/media/orion-tour.gif

Set Shell "bash"
Set Theme "Dracula"
Set FontSize 20
Set Width 1200
Set Height 700
Set Padding 20
Set TypingSpeed 60ms
Set PlaybackSpeed 1

Type "orion demo"
Enter
Sleep 5s

Type "orion scan tests/fixtures/showcase_repo"
Enter
Sleep 6s

Type "orion explain RSA"
Enter
Sleep 4s
