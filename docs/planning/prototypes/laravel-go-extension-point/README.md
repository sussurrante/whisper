# Prototype: a named transcription provider in Laravel Go 0.5.0 (#65)

Throwaway. Never promoted to production code. Answers
[#65](https://github.com/sussurrante/whisper/issues/65); the findings are in
`docs/planning/research/laravel-go-extension-point.md`.

It registers fake transcription providers (canned text, no inference) with
`go.laravel.com` v0.5.0 (commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`) in a
real `laravel.App`, and the tests are the assertions:

```sh
cd docs/planning/prototypes/laravel-go-extension-point
go test -count=1 -v ./...        # needs Go 1.27 or newer; fetches go.laravel.com v0.5.0 (go.sum pins it)
```

Result of the run on 2026-12-23 (go1.27.1 linux/amd64): `ok`, 11 test functions,
the failover one with 21 sub-cases (`result.log`).

| Test | Question it answers |
|---|---|
| `TestPackageRegistersNamedProviderSelectedByEnv` | A package registers through `Registrar.AIProvider`; `AI_TRANSCRIPTION_PROVIDER` selects it; what the provider sees (timeout, ctx, language, audio, model) |
| `TestEnvNameIsLowercasedAndUnknownNameFailsAtRun` | Env value lowercased; an unknown name fails at `Run`, not at `New` |
| `TestTranscriptionOnlyTypeIsNotATextProvider` | The `TextProvider` stub is the price of the Registrar route; the name also becomes a text provider |
| `TestRegisterServiceNeedsTheAppNotAPackage` | `Registry.RegisterService` takes a transcription-only provider, but only from code that holds the app |
| `TestOptionsServicesCanRegisterService` | The app's `Options.Services` receives the `*App`, so app code can call `RegisterService` without a stub |
| `TestCustomServicePerCall` | The per-call floor |
| `TestNameNotRegistryKeyIsWhatTheFrameworkUses` | `Name()`, not the registered key, names the provider in the response and keys provider options |
| `TestTimeoutIsAdvisoryAndCtxIsTheCallers` | `Timeout` is a value, not a deadline; default 120 s equals an explicit 120 s; the caller's ctx passes through |
| `TestFailoverEligibility` | Which errors move to the next provider, and how a custom error type maps |
| `TestURLAudioIsNotResolved` | A remote URL reaches the provider unresolved |
| `TestResponseHasNoLanguageField` | Tripwire: fails when upstream adds a language field |

`go.sum` is committed so the run is reproducible; the module path
`example.invalid/...` is never published.
