# Turnraft

## Purpose
Developers expand project folders to browse and search local conversations across coding agents. Conversation previews and batch selection share the same project navigator. They need their multi-turn text history in the same project when switching agents. A local copy should be readable by the destination client, leave the source unchanged, and make skipped content visible before writing.

## Platform
A desktop utility and a terminal command. Initial validation targets macOS. Web technology renders the desktop UI inside Tauri.

## Stack
Rust and Tauri share the migration engine. Static HTML, CSS and JavaScript keep the desktop renderer local. File formats have independent adapters. The initial scope is user and assistant text. Migration and usage reporting do not need credentials. API profiles are a separate, opt-in workflow. Show the destination and backup before modifying a client’s native settings. Never expose saved keys in the renderer. Only an explicit request to list models contacts an endpoint, and that request carries no conversation history.

## Working decisions
Turnraft provides Simplified Chinese and English interfaces. The project is published under the MIT license.
