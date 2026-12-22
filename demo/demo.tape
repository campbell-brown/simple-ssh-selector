# Records demo/demo.gif for the README. CONTRIBUTING.md has the commands to run it.
Output demo/demo.gif

Set Shell "bash"
Set FontSize 18
Set Width 1200
Set Height 330
Set Padding 20
Set TypingSpeed 90ms

# Unseen setup: a copy of the fake home folder, so sss's history is not written into the checkout,
# and the Linux build of sss and the fake ssh first on PATH.
Hide
Type "cp -r demo/home /tmp/home && mkdir /tmp/bin && cp demo/ssh target/linux/release/sss /tmp/bin && chmod +x /tmp/bin/ssh"
Enter
Type "export HOME=/tmp/home PATH=/tmp/bin:$PATH PS1='$ ' && clear"
Enter
Sleep 500ms
Show

Type "sss"
Sleep 500ms
Enter
Wait+Screen /6.6/
Sleep 2s

Down
Sleep 700ms
Down
Sleep 700ms
Up
Sleep 1s

# The filter searches every column: an address, a jump host, a tag, then a name.
Type "10.1"
Sleep 2s
Backspace 4
Type "jump"
Sleep 2s
Backspace 4
Type "server"
Sleep 2s
Backspace 6
Type "web"
Sleep 2s
Enter
Wait+Screen /Connecting/
Sleep 2s
