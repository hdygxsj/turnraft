# Turnraft

## Purpose
Developers expand project folders to browse and search local conversations across coding agents. Conversation previews and batch selection share the same project navigator. They need their multi-turn text history in the same project when switching agents. A local copy should be readable by the destination client, leave the source unchanged, and make skipped content visible before writing.

## Platform
A desktop utility and a terminal command. Initial validation targets macOS. Web technology renders the desktop UI inside Tauri.

## Stack
Rust and Tauri share the session copy engine. Static HTML, CSS and JavaScript keep the desktop renderer local. File formats have independent adapters. The preview keeps conversation text and groups historical calls, results, saved summaries and attachments. Target capabilities determine which records can be written natively. Copying and usage reporting do not need credentials. API profiles are a separate, opt-in workflow. Show the destination and backup before modifying a client’s native settings. Never expose saved keys in the renderer. Model discovery, Git installs and MCP probes require explicit action. Local MCP command tests require native confirmation. Browsing and copying session text stay local. Teams can explicitly invoke installed agent CLIs, which may send workspace content and reports to the configured providers. In chat, the lead replies directly or delegates to named instances via turnraft/v1. A lead may request further work after each report. The one-shot plan mode remains available. Turnraft holds one workspace lock per run and keeps a local task history. A parallel review can run two to four read-only assignments within that lock. With Lead picks, users authorize a pool and a limit for one message. The lead can answer directly or choose up to four reviewers from the pool. Desktop alerts, reply monitoring and the companion window are opt-in.

## Working decisions
Turnraft provides Simplified Chinese and English interfaces. All dropdown menus use custom controls, including inside dialogs. Use `picker()` from `ui/picker.js` for single-choice fields. The project is published under the MIT license.
