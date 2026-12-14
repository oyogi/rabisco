# 3. 8-bit weights, float activations

**Context.** The float model needs ~380 MB (image) + ~1.1 GB (text). Standard dynamic int8 quantisation shrinks it 4x but SigLIP has activation outliers: cosine to the float model fell to 0.77 on real photos.

**Decision.** Quantise *weights* only (`MatMulNBits`, 8 bits, blocks of 128) and keep activations in float. Store the 256k x 768 token table as int8 rows outside the graph and gather the few rows a query needs from a memory map.

**Consequences.** Cosine to the float model is 0.9997; files are 105 MB (image) and 91 MB + 198 MB mapped (text). Typing a description touches a few kilobytes of the table, not 198 MB.
