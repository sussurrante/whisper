# ext-ffi availability across common Laravel PHP environments

Researched 2026-12-19. Facts only; "unknown" = no primary source found.

## Summary table

| # | Environment | ext-ffi present by default | ffi.enable | Confidence |
|---|---|---|---|---|
| 1 | Laravel Sail 8.3/8.4/8.5 | **Yes** (transitively, via `php8.x-common`) | php.net default `preload` (not overridden in Dockerfile) | Package contents verified (Debian `php8.4-common`); Sail image not run |
| 2 | Laravel Herd (macOS) | **Yes** (documented, statically compiled) | unknown (default `preload` unless Herd's php.ini overrides; Herd php.ini is user-editable) | Doc-verified for presence |
| 3 | Laravel Forge | **Probably yes, unverified** (Sury `php8.x-cli/fpm` depend on `php8.x-common`, which ships ffi); Forge docs have no extension list | unknown; default `preload` | Inference |
| 4a | Laravel Cloud | **No** (not in official extension list) | n/a | Doc-verified |
| 4b | Laravel Vapor | **Unknown** (no official extension list found) | unknown | - |
| 5 | Debian/Ubuntu/Sury `php8.x-cli` | **Yes**, in `php8.x-common` (`ffi.so`), enabled by `conf.d/20-ffi.ini` (`extension=ffi.so`) | `preload` (upstream default; php.ini-production has it commented out) | Verified from package file list |
| 6 | Homebrew `php` formula | **Yes** (`--with-ffi`, built in, not shared) | `preload` default | Verified from formula |
| 7 | serversideup/php, official `php` Docker | **No** (official: no `--with-ffi`; serversideup adds only mbstring, opcache, pcntl, pdo_mysql, pdo_pgsql, redis, zip, mysqli) | n/a | Verified (Dockerfile/docs); serversideup can add via `install-php-extensions ffi` |
| 8 | FrankenPHP static / Docker | **No** (not in default `craft.yml` static list; Docker image only adds `install-php-extensions` tool) | n/a | Verified |

**Key caveat: `ffi.enable` defaults to `preload`.** This means the FFI API works only in the CLI SAPI (SAPI name exactly `cli`) and in preloaded files. Under PHP-FPM, `cli-server` (`php artisan serve`, which Sail uses) or FrankenPHP/Octane, `FFI::cdef()`/`FFI::load()` throws "FFI API is restricted by "ffi.enable" configuration directive" unless `ffi.enable=true`. The directive is `PHP_INI_SYSTEM`, so it cannot be set with `ini_set()` or `.user.ini`. Queue workers and Artisan commands (CLI SAPI) are fine.

## Evidence

### Upstream semantics of ffi.enable
- `ext/ffi/ffi.c` (PHP-8.4): `ZEND_INI_ENTRY_EX("ffi.enable", "preload", ZEND_INI_SYSTEM, ...)` at line 5343; `FFI_G(is_cli) = strcmp(sapi_module.name, "cli") == 0` at line 5481; `zend_ffi_validate_api_restriction()` at lines 2992-3006 allows the call only if `is_cli`, or the caller is preloaded, or compiling preload. https://raw.githubusercontent.com/php/php-src/PHP-8.4/ext/ffi/ffi.c
- `php.ini-production` lines 1843-1848: `;ffi.enable=preload` with note `"preload" - enabled in CLI scripts and preloaded files (default)`. https://raw.githubusercontent.com/php/php-src/PHP-8.4/php.ini-production
- Manual: default `"preload"`, INI_SYSTEM. https://www.php.net/manual/en/ffi.configuration.php

### 1. Laravel Sail
- `runtimes/{8.3,8.4,8.5}/Dockerfile` on 1.x: base `ubuntu:24.04`, adds Sury PPA, installs `php8.x-cli php8.x-dev php8.x-pgsql ... php8.x-xdebug` (lines ~35-59). No ffi package is named; `grep -i ffi` finds nothing in any of the three. The optional `PHP_EXTENSIONS` hook (line ~80) installs `php8.x-$ext` only if set.
- ffi arrives via `php8.x-cli` -> `php8.x-common` (see 5). Not confirmed by running the image.
- No `ffi.enable` override. Sail serves with `php artisan serve` (SAPI `cli-server`), so web requests would hit the preload restriction while Artisan/queue CLI works (my inference from `is_cli` code above; the Sail serve command was not re-checked).
- https://raw.githubusercontent.com/laravel/sail/1.x/runtimes/8.4/Dockerfile (same path for 8.3, 8.5)

### 2. Laravel Herd (macOS)
- Herd docs "Included PHP Extensions" has an `ffi` entry: "allows PHP to call functions written in other languages (like C) directly". The page says the list is the common extensions "pre-installed on any Laravel Forge provisioned server". https://herd.laravel.com/docs/macos/technology/php-extensions.md
- The same page says Herd uses static PHP binaries and extensions that cannot be statically compiled must be built through Homebrew/pecl (line ~241). So ffi is compiled in.
- `ffi.enable`: no Herd source found. Herd php.ini lives at `~/Library/Application Support/Herd/config/php/<version>/php.ini` (per search summary of Herd docs; not independently re-verified).

### 3. Laravel Forge
- Forge PHP docs (https://laravel.com/forge/docs/servers/php.md) cover version management only; no extension list. Forge's provisioning script is not public. A community gist of a Forge-like script installs `php8.3-fpm php8.3-cli php8.3-dev php8.3-pgsql ...` with no ffi package (https://gist.github.com/phpfour/ac59c1ef98bce567c3db07272004d1bd, unofficial).
- Only official-ish claim: Herd docs saying its list equals Forge's pre-installed set (including ffi). This is Herd's statement, not Forge's.
- Verify with `php -m | grep -i ffi` on a real Forge server.

### 4. Laravel Cloud / Vapor
- Cloud "PHP extensions" list: `apcu, bcmath, calendar, Core, ctype, curl, date, dom, ev, excimer, exif, fileinfo, filter, ftp, gd, gettext, gmp, grpc, hash, iconv, igbinary, imagick, imap, intl, json, ldap, libxml, mbstring, mongodb, msgpack, mysqli, mysqlnd, openssl, pcntl, pcre, PDO, pdo_mysql, pdo_pgsql, pdo_sqlite, pdo_sqlsrv, Phar, posix, pspell, random, readline, redis, Reflection, session, shmop, SimpleXML, soap, sockets, sodium, SPL, sqlite3, sqlsrv, standard, tokenizer, xml, xmlreader, xmlwriter, xsl, Zend OPcache, zip, zlib`. **ffi absent.** https://cloud.laravel.com/docs/environments.md (section "PHP extensions"). Cloud's base-images page lists `libffi-dev` only as a build header (https://laravel.com/cloud/docs/base-images.md), which does not mean the extension is loaded. Octane on Cloud uses FrankenPHP.
- Vapor: no official extension list found. Vapor's Docker runtime lets you install extensions via your Dockerfile (https://laravel.com/blog/vapor-docker-based-deployments), so ffi could be added there; native runtime contents unknown. Check with `vapor command --command="php -m"`.

### 5. Debian / Ubuntu / Sury
- Debian `php8.4-common` file list contains `/usr/lib/php/20240924/ffi.so` and `/usr/share/php8.4-common/common/ffi.ini`. https://packages.debian.org/sid/amd64/php8.4-common/filelist
- Ubuntu noble `php8.3-common` file list: `/usr/lib/php/20230831/ffi.so`, `/usr/share/php8.3-common/common/ffi.ini`. https://packages.ubuntu.com/noble/amd64/php8.3-common/filelist
- `ffi.ini` content (seen locally on this machine under `/usr/share/php*-common/common/ffi.ini`): `; priority=20` / `extension=ffi.so`. Installed and enabled via `conf.d/20-ffi.ini` symlinks (seen here). There is no separate `php8.x-ffi` package. (Sury and Debian packages share the same source layout; sury file list itself was not fetched.)
- `ffi.enable` is not set in `ffi.ini`, so the built-in default `preload` applies unless the SAPI php.ini sets it. Debian's `php.ini-production` is derived from upstream by `sed` (`debian/rules` lines 476-489); upstream has it commented out.
- Debian source: https://sources.debian.org/data/main/p/php8.4/8.4.28-3/debian/rules

### 6. Homebrew `php`
- `Formula/p/php.rb` line 185: `--with-ffi` (not `=shared`, so built into the binary); line 81: `uses_from_macos "libffi"`. https://raw.githubusercontent.com/Homebrew/homebrew-core/master/Formula/p/php.rb

### 7. Docker images
- Official `docker-library/php` 8.4 bookworm cli Dockerfile configure flags: `--with-mhash --with-pic --enable-mbstring --enable-mysqlnd --with-password-argon2 --with-sodium=shared --with-pdo-sqlite --with-sqlite3 --with-curl --with-iconv --with-openssl --with-readline --with-zlib`. No `--with-ffi`, no libffi. https://raw.githubusercontent.com/docker-library/php/master/8.4/bookworm/cli/Dockerfile (docker-php-ext-install ffi is possible after installing libffi-dev; not default)
- serversideup/php: built on official images; adds mbstring, opcache, pcntl, pdo_mysql, pdo_pgsql, redis, zip (mysqli for fpm-apache). Nothing about ffi. https://raw.githubusercontent.com/serversideup/docker-php/main/docs/content/docs/1.getting-started/6.default-configurations.md; extension install via `install-php-extensions`: https://serversideup.net/open-source/docker-php/docs/customizing-the-image/installing-additional-php-extensions

### 8. FrankenPHP
- Static build default list (`craft.yml` `extensions:` line) has no `ffi` (checked with grep; list includes e.g. xml, xmlreader, xmlwriter, zip, zlib). Static builds cannot load dynamic extensions; you rebuild with `PHP_EXTENSIONS=...,ffi`. https://raw.githubusercontent.com/php/frankenphp/main/craft.yml and https://raw.githubusercontent.com/php/frankenphp/main/docs/static.md
- Official Docker image: Dockerfile only installs `install-php-extensions`; no ffi in the repo's Dockerfile grep. (Base image is the official `php` ZTS image, which lacks ffi.) Not verified by running the image.
- Also note: Static FFI via a fully static musl binary cannot `dlopen` glibc shared libs in practice; not verified here.

## macOS hardened runtime / library validation (Herd, Homebrew)
- **Not verified.** I found no primary source stating whether Herd's static PHP binary or Homebrew's PHP is signed with the hardened runtime.
- Context from Apple: Hardened Runtime enables library validation by default, so a process can only load libraries signed by the same team or Apple; the opt-out is entitlement `com.apple.security.cs.disable-library-validation`. https://developer.apple.com/documentation/security/hardened-runtime.md and https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.disable-library-validation
- Indirect evidence only: Herd's docs describe loading Homebrew/pecl-built `.so` extensions into its binary (https://herd.laravel.com/docs/macos/technology/php-extensions.md), and Homebrew PHP loads locally built `.so` files routinely. That implies library validation is not enforced for either, but this is inference. Test directly: `codesign -dvvv $(which php)` and look for `flags=0x10000(runtime)`.

## Open items to verify empirically
1. `docker run laravelsail/php84-composer` or a built Sail image: `php -m | grep ffi; php -i | grep ffi.enable`.
2. A real Forge server: `php -m`, and FPM `ffi.enable`.
3. Herd: `php -i | grep ffi` and `codesign -dvvv` on the Herd PHP binary.
4. Vapor native runtime: `vapor command --command="php -m"`.
