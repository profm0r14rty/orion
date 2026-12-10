# Shared settings and setup for every Orion media tape.
# Sourced by tour.tape, tui.tape and screens.tape.

Set Shell bash
Set FontSize 18
Set Width 1280
Set Height 720
Set Padding 24
Set TypingSpeed 45ms

# The Orion palette. VHS theme fields are the base 16 colours plus
# foreground, background, selection and cursor.
Set Theme { "name": "Orion", "black": "#252422", "red": "#EB5E28", "green": "#8FB69C", "yellow": "#F2A33A", "blue": "#CCC5B9", "magenta": "#EB5E28", "cyan": "#8FB69C", "white": "#FFFCF2", "brightBlack": "#8A847A", "brightRed": "#F58A5C", "brightGreen": "#B4D3BC", "brightYellow": "#FFC06A", "brightBlue": "#E5DFD4", "brightMagenta": "#F58A5C", "brightCyan": "#B4D3BC", "brightWhite": "#FFFCF2", "background": "#252422", "foreground": "#FFFCF2", "selection": "#3A3834", "cursor": "#EB5E28" }

# VHS starts a clean shell, so put the release binary on PATH before the
# recording becomes visible.
Hide
Type "export PATH=$PWD/target/release:$PATH PS1='> ' && clear"
Enter
Show
