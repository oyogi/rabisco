# 5. One memory-mapped, immutable index file

**Context.** A personal library has 10^3–10^5 pictures. A database would add a dependency and parsing cost; the data is append-mostly and fits in memory.

**Decision.** A single versioned file of 64-byte aligned columns (ids, metadata, int8 embeddings, shape bits, colour grids), mapped read-only. Updates write a complete new file and rename it over the old one.

**Consequences.** Opening is instant and costs no allocation; scans are linear SIMD loops (~2 KB per picture). Readers never see partial writes and need no locks. Long first runs checkpoint every 20 s, so search works while indexing.
