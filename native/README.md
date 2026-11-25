# Open CASCADE binding

CADex uses facilities provided by the Open CASCADE Technology software. The Rust geometry layer links OCCT through cadrum. The C++ binding exposes OCCT's solid validity, self-intersection and minimum-distance checks. It also reads the coordinates of topological vertices for dimension snapping in the viewer. A STEP export with invalid cylindrical trims can re-express a spline edge on its unchanged cylindrical support in a private B-rep copy.

`occt-8.0.1-headers.tar.xz` contains 227 unmodified OCCT headers and the original `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`. The headers come from the `inc` directory of the OCCT 8.0.1 revision 4 SDK distributed with cadrum 0.9.2. The archive is 229,444 bytes. Its SHA-256 is `861477c25181582d218deae020244cfc24b6b20743c27d32d3376ca9e1f0a6eb`. [Pinned SDK release](https://github.com/lzpel/cadrum/releases/tag/occt-8_0_1_rev4)

The archive includes the transitive closure of literal `#include` directives in the native C++ sources and local headers whose targets exist in the SDK include directory. Platform-conditional includes are traversed before preprocessing. Entries use their original bytes and appear in lexical order in a USTAR archive, with Unix mode 0644, timestamp zero, owner and group IDs zero, and empty owner/group names. The archive uses XZ preset 6 with its default CRC64 check. To update the binding, run `python native/pack_headers.py PATH_TO_EXTRACTED_SDK` and update its provenance and digest.

Cargo unpacks these headers into the private build output directory. The runtime dependency on cadrum installs the native kernel libraries. This ordering lets Cargo compile the binding and its dependencies in parallel during a first install.
