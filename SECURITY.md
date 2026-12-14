# Security

Report vulnerabilities privately through [GitHub security advisories](https://github.com/oyogi/rabisco/security/advisories/new).
Rabisco never uses the network at run time; the most sensitive surfaces are
file decoding and the index reader, both of which reject malformed input.
