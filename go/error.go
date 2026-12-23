package whisper

import "errors"

// Category is the specification's stable name for one kind of failure, the same in every
// language package (spec/errors.json). Its value is the wire code. Category is itself an error,
// so errors.Is(err, whisper.ModelMissing) works through (*Error).Is, as with syscall.Errno.
//
// New categories arrive in specification minors: a switch over categories needs a default branch.
type Category string

// The 26 categories of spec 1.0, valued as the wire codes. AdapterUnavailable and CoreCrashed are
// never produced by this package (it has one adapter, a library that fails to load after its hash matched
// is internal, and a native crash takes down the process)
// but stay in the list so the names match the specification.
const (
	InvalidOptions         Category = "invalid_options"
	UnknownModel           Category = "unknown_model"
	AudioUnreadable        Category = "audio_unreadable"
	AudioUnsupported       Category = "audio_unsupported"
	AudioCorrupt           Category = "audio_corrupt"
	DecoderFailed          Category = "decoder_failed"
	ModelMissing           Category = "model_missing"
	ModelCorrupt           Category = "model_corrupt"
	ModelFormatUnsupported Category = "model_format_unsupported"
	ModelLoadFailed        Category = "model_load_failed"
	DownloadFailed         Category = "download_failed"
	VerificationFailed     Category = "verification_failed"
	InsufficientDiskSpace  Category = "insufficient_disk_space"
	Offline                Category = "offline"
	CacheUnusable          Category = "cache_unusable"
	CoreNotInstalled       Category = "core_not_installed"
	CoreVerificationFailed Category = "core_verification_failed"
	CoreVersionMismatch    Category = "core_version_mismatch"
	PlatformUnsupported    Category = "platform_unsupported"
	CpuUnsupported         Category = "cpu_unsupported"
	AdapterUnavailable     Category = "adapter_unavailable"
	Aborted                Category = "aborted"
	Timeout                Category = "timeout"
	InferenceFailed        Category = "inference_failed"
	CoreCrashed            Category = "core_crashed"
	Internal               Category = "internal"
)

// Group is one of the specification's six groups of categories.
type Group string

const (
	GroupUsage           Group = "usage"
	GroupAudio           Group = "audio"
	GroupModel           Group = "model"
	GroupModelManagement Group = "model_management"
	GroupNativeCore      Group = "native_core"
	GroupRunOutcome      Group = "run_outcome"
)

var groupOf = map[Category]Group{
	InvalidOptions: GroupUsage, UnknownModel: GroupUsage,
	AudioUnreadable: GroupAudio, AudioUnsupported: GroupAudio, AudioCorrupt: GroupAudio, DecoderFailed: GroupAudio,
	ModelMissing: GroupModel, ModelCorrupt: GroupModel, ModelFormatUnsupported: GroupModel, ModelLoadFailed: GroupModel,
	DownloadFailed: GroupModelManagement, VerificationFailed: GroupModelManagement, InsufficientDiskSpace: GroupModelManagement,
	Offline: GroupModelManagement, CacheUnusable: GroupModelManagement,
	CoreNotInstalled: GroupNativeCore, CoreVerificationFailed: GroupNativeCore, CoreVersionMismatch: GroupNativeCore,
	PlatformUnsupported: GroupNativeCore, CpuUnsupported: GroupNativeCore, AdapterUnavailable: GroupNativeCore,
	Aborted: GroupRunOutcome, Timeout: GroupRunOutcome, InferenceFailed: GroupRunOutcome, CoreCrashed: GroupRunOutcome,
	Internal: GroupRunOutcome,
}

// Categories lists every category this package knows, in the specification's order.
func Categories() []Category {
	return []Category{
		InvalidOptions, UnknownModel, AudioUnreadable, AudioUnsupported, AudioCorrupt, DecoderFailed,
		ModelMissing, ModelCorrupt, ModelFormatUnsupported, ModelLoadFailed,
		DownloadFailed, VerificationFailed, InsufficientDiskSpace, Offline, CacheUnusable,
		CoreNotInstalled, CoreVerificationFailed, CoreVersionMismatch, PlatformUnsupported, CpuUnsupported, AdapterUnavailable,
		Aborted, Timeout, InferenceFailed, CoreCrashed, Internal,
	}
}

// CategoryFromCode maps a wire code to its Category. A code this package does not know (a later
// specification minor) is Internal.
func CategoryFromCode(code string) Category {
	if _, ok := groupOf[Category(code)]; ok {
		return Category(code)
	}
	return Internal
}

// Group is the group the category belongs to; an unknown category is in GroupRunOutcome, like Internal.
func (c Category) Group() Group {
	if g, ok := groupOf[c]; ok {
		return g
	}
	return GroupRunOutcome
}

// Error makes a Category an error, so it can be an errors.Is target.
func (c Category) Error() string { return string(c) }

// Error makes a Group an error, so it can be an errors.Is target.
func (g Group) Error() string { return string(g) }

// Error is what every failure of this package is: a Category and a message. The category is the
// contract; the message is for people and may change.
type Error struct {
	Category Category
	Message  string
	err      error
}

// NewError makes an *Error, for code that stands in for the package (fakes, wrappers).
func NewError(category Category, message string) *Error {
	return &Error{Category: category, Message: message}
}

// NewErrorFrom is NewError with a cause, which Unwrap gives (a fake of a Timeout or an abort carries the
// context's error, as the real call does).
func NewErrorFrom(category Category, message string, cause error) *Error {
	return &Error{Category: category, Message: message, err: cause}
}

// ContextError is the *Error a context's error is for a call: DeadlineExceeded is a Timeout, anything
// else (Canceled) an Aborted, either unwrapping to err.
func ContextError(err error) *Error { return ctxError(err).(*Error) }

func newErrorf(category Category, cause error, message string) *Error {
	return &Error{Category: category, Message: message, err: cause}
}

func (e *Error) Error() string { return string(e.Category) + ": " + e.Message }

// Unwrap gives the cause, when there is one: for a Timeout or an abort, the context's error.
func (e *Error) Unwrap() error { return e.err }

// Is matches a Category or a Group target.
func (e *Error) Is(target error) bool {
	switch t := target.(type) {
	case Category:
		return e.Category == t
	case Group:
		return e.Category.Group() == t
	}
	return false
}

func asError(err error, target **Error) bool { return errors.As(err, target) }
