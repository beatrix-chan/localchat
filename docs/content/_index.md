+++
title = "LocalChat"
sort_by = "weight"
+++

LocalChat is a Rust project for temporary chat sessions with a six-digit PIN. Sessions live in memory only.

**Status: early development.** The shared crates are built. LocalChat TUI can create and join local network sessions and chat, and LocalChat Web can create and join hosted web sessions and chat in a browser. The Render public demo is not deployed yet. Pages say plainly what is built and what is planned.

{% <devlab.cards> %}
{% <devlab.card title="User manual" href="@/user-manual/_index.md"> %}
For people who want to use LocalChat.
{% </devlab.card> %}
{% <devlab.card title="User manual" href="@/developer-guide/_index.md"> %}
For contributors or developers who want to build a similar project.
{% </devlab.card> %}
{% </devlab.cards> %}

{% <devlab.callout type="info" title="Note"> %}
Hosted web sessions are separated from local network sessions. This service does not discover, connect to, or relay messages to sessions running on your local network.
{% </devlab.callout> %}
