# Security

Please report a security problem privately, with the **Report a vulnerability** button on this
repository's **Security** tab, rather than in a public issue.

Peach reads files it cannot trust: disc images (`.cue` sheets and their `.bin` tracks, `.chd`,
`.iso`, `.m3u` playlists), backup RAM files (`internal.bup`), save states and its settings file.
A crash, hang or memory error that a crafted file can cause is worth reporting.
