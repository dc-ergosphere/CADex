# Inspect a 3D model

Run `cadex view PROJECT [OBJECT]` to open the local 3D viewer in the default browser. Omitting the object selects the largest top-level assembly or a standalone part. The command prints the URL, object ID and source revision. Keep it running while reviewing the model. Ctrl+C closes the server. Use `--no-open` to receive the URL in JSON and `--port` to choose a specific port.

```powershell
.\cadex.exe view examples/fixture.json inspection_fixture
```

The viewer follows the interaction model of ATK Mesh. Drag to orbit, right-drag or Shift-drag to pan, and scroll to zoom. Use the view controls for an isometric or orthographic orientation and Fit to frame the visible geometry. Switch between shaded faces, shaded faces with edges, and wireframe. The edge display follows the CAD model's boundary curves. Use the occurrence list to hide individual components or isolate one instance of a repeated part.

Click a surface to pick its occurrence and coordinates in model millimetres. For a live project, the JSON endpoint at `/selection` carries the current pick. The `surface` command resolves the pick against the trimmed solid. The viewer refreshes after a project edit. A saved HTML view embeds the geometry and browser code and opens from disk without a running CADex process.

```powershell
.\cadex.exe export examples/fixture.json inspection_fixture fixture.html
.\cadex.exe capture examples/fixture.json inspection_fixture fixture.png --view iso --mode edges
.\cadex.exe capture examples/fixture.json inspection_fixture nest.png --occurrence upper --view top
```

`capture` renders a PNG directly in Rust using the placed solids, surface normals and CAD edges. Its orthographic views are `iso`, `top`, `bottom`, `front`, `back`, `left` and `right`. The available modes are `shaded`, `edges` and `wireframe`. Set `--width` and `--height` in pixels. For an assembly, `--occurrence` accepts a leaf path or a subassembly path from `tree`. The result records the view, visible occurrences, pixel size and triangle count. Use the native measurement commands for dimensions.

Every manufacturing package includes a self-contained HTML view for each top-level design. Open the corresponding file listed in the manifest's `views` map.

The browser implementation adapts the camera interaction, axis control and lighting from the MIT-licensed ATK Mesh viewer at revision `67ae6b9`. CADex supplies its own placed B-rep surfaces, CAD edges, occurrence identities and selection verification. The browser code and binary distribution carry the upstream notice. [ATK Mesh source at the reference revision](https://github.com/NathanChambers/mesh-workbench/tree/67ae6b9199ba7f94b103de89477c8db6decd73f5/web)
