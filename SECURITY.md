# Reporting a security problem

Please do not open a public issue. Use "Report a vulnerability" under this repository's Security tab.
Say what you did, what happened, and which version (commit) you used. You will get an answer, but this is a
spare-time project, so it can take a few days.

Things we already know:

- Programs that run as your user can read what the dashboard and the window can read. That includes the agents.
- The desktop window's voice service accepts commands from any program that runs as your user.
- A calendar address is a password. It is kept in a file only your user can read, not encrypted.
