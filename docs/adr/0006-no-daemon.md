# 6. No background daemon

**Context.** A resident indexer would keep a model in memory all day for a tool used occasionally.

**Decision.** The index is refreshed when Rabisco opens (stat-only for unchanged files) and on demand. The app is D-Bus activatable, so GNOME Shell starts it for a search and it exits after 60 s idle. Encoders unload after 90 s without searches.

**Consequences.** Zero memory when not in use. Pictures added while Rabisco is closed are indexed the next time it opens; desktop thumbnails make that fast.
