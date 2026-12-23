module github.com/sussurrante/whisper-go/conformance-driver

go 1.26

require github.com/sussurrante/whisper-go v0.0.0

require github.com/ebitengine/purego v0.11.3 // indirect

// The driver runs the cases through the module's public API only, so it is a module of its own: it
// cannot import internal packages, and it is not part of the read-only split.
replace github.com/sussurrante/whisper-go => ../
