# Security

This is a read-only client for public Luogu data. Do not add login/session cookies
or attach credentials to bug reports. Report security issues through this
repository's private GitHub vulnerability reporting feature when available;
otherwise contact the maintainer privately before posting exploit details.

Local judging executes your C++ program with your user's privileges. Time and
output limits are convenience limits, **not a security sandbox**; do not run
untrusted submissions. Do not expose the catalog HTTP server to untrusted networks.
Configuration can choose an executable/compiler and code template; treat config
files like executable project files and review untrusted configs before use.
