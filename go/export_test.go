package whisper

import "time"

// ActiveJobs is the number of calls whose abort state is still registered with the once-registered
// callback: it must be zero when no call is running (a leak here is a callback-state leak).
func ActiveJobs() int {
	n := 0
	jobs.Range(func(_, _ any) bool { n++; return true })
	return n
}

// SetStallTimeout shortens the read watchdog of downloads for a test and returns the restore.
func SetStallTimeout(d time.Duration) func() {
	old := stallTimeout
	stallTimeout = d
	return func() { stallTimeout = old }
}
