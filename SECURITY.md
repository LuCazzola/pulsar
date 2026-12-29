# Report a security fault

Pulsar starts coding agents on your computer, so a hole in it matters. Please report one in private:

1. Open [a private report](https://github.com/LuCazzola/pulsar/security/advisories/new). Only the owner sees it.
2. Say which version you have (`pulsar --version`), what an attacker does, and what they get.

Do not open a public issue for it, and do not try it on a repository or a computer of another person.

One person maintains pulsar, so no answer has a fixed time. The repair comes as a new release, and `pulsar update`
brings it. The report becomes public after that release, with your name if you want.

**Which versions get repairs:** the newest one only.

**What counts:** a way for text of a stranger, an agent's session, a repository or a web page to do more than
[docs/safety.md](docs/safety.md) allows. Also a way to give a computer a release without the owner's seal. That page has
a list of what pulsar does not cover: a new way to use one of these is still worth a report.
