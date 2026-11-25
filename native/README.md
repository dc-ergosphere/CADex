# Open CASCADE binding

CADex uses facilities provided by the Open CASCADE Technology software. The Rust geometry layer links OCCT through cadrum. The C++ binding exposes OCCT's solid validity, self-intersection and minimum-distance checks. It also reads the coordinates of topological vertices for dimension snapping in the viewer.

`occt-8.0.1-headers.tar.xz` contains 167 unmodified OCCT headers and the original `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`. The headers come from the `inc` directory of the OCCT 8.0.1 revision 4 SDK distributed with cadrum 0.9.2. The archive is 171,340 bytes. Its SHA-256 is `5830124ce499b9ba8289e505b7e12a258c55052e025b27190a4fd95301715430`. [Pinned SDK release](https://github.com/lzpel/cadrum/releases/tag/occt-8_0_1_rev4)

The archive includes the transitive closure of literal `#include` directives in `check_solid.cpp` whose targets exist in the SDK include directory. Platform-conditional includes are traversed before preprocessing. Entries use their original bytes and appear in lexical order in a USTAR archive, with Unix mode 0644, timestamp zero, owner and group IDs zero, and empty owner/group names. The archive uses XZ preset 6 with its default CRC64 check. To update the binding, regenerate the header subset from the matching SDK and update its provenance and digest.

Cargo unpacks these headers into the private build output directory. The runtime dependency on cadrum installs the native kernel libraries. This ordering lets Cargo compile the binding and its dependencies in parallel during a first install.
