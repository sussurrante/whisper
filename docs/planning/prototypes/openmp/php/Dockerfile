FROM ubuntu:24.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq php8.3-cli php8.3-imagick libgomp1 patchelf python3 util-linux procps >/dev/null && rm -rf /var/lib/apt/lists/*
