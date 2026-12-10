# Renders docs/media/orion-tour.gif with vhs (https://github.com/charmbracelet/vhs).
# Settings and the release-binary PATH setup live in common.tape.

Output docs/media/orion-tour.gif

Source docs/media/common.tape

Type "orion demo"
Enter
Sleep 4s

Type "clear"
Enter
Sleep 500ms

Type "orion scan tests/fixtures/showcase_repo"
Enter
Sleep 5s

Type "clear"
Enter
Sleep 500ms

Type "orion explain RSA"
Enter
Sleep 4s

Sleep 2s
