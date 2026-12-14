# 4. Close the modality gap at query time

**Context.** Sketches embed far from photos: their mean vector has norm 0.88, so every sketch looks alike to cosine similarity.

**Decision.** Subtract the mean sketch (and mean text) embedding from queries before comparing; never alter photo embeddings. The sketch mean comes from Quick, Draw! doodles (CC BY 4.0), not from the benchmark.

**Consequences.** Top-1 on Sketchy roughly doubles (8.2% to 15.4% on validation). The index is independent of the collection, so adding pictures never invalidates it.
