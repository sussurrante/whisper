#!/bin/bash
# Runs INSIDE quay.io/pypa/manylinux_2_28_x86_64 with prototypes/ mounted at /p.
# Builds static libomp (LLVM 20.1.8, GCC from the image) then the OMP-on core, twice (dynamic / static libstdc++ + libgcc).
set -ex
git config --global safe.directory '*'
export PATH=/opt/python/cp312-cp312/bin:$PATH
pip install -q cmake >/dev/null 2>&1
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null 2>&1
. $HOME/.cargo/env
gcc --version | head -1; cmake --version | head -1; rustc -V; ldd --version | head -1
W=/tmp/w; mkdir -p $W; B=$W/libomp-build
cmake -G "Unix Makefiles" -S /p/openmp/llvm-src/runtimes -B $B -DCMAKE_BUILD_TYPE=Release -DLLVM_ENABLE_RUNTIMES=openmp \
  -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ -DLIBOMP_ENABLE_SHARED=OFF -DCLANG_VERSION_MAJOR=20 \
  -DCMAKE_C_FLAGS="-fPIC -I$B/lib/clang/20/include" -DCMAKE_CXX_FLAGS="-fPIC -I$B/lib/clang/20/include" \
  -DLLVM_INCLUDE_TESTS=OFF -DOPENMP_ENABLE_LIBOMPTARGET=OFF -DOPENMP_ENABLE_OMPT_TOOLS=OFF -DLIBOMP_OMPT_SUPPORT=OFF -DLIBOMP_OMPD_SUPPORT=OFF \
  -DCMAKE_INSTALL_PREFIX=$W/libomp-install >/dev/null
make -C $B -j16 2>&1 | tail -2; make -C $B install >/dev/null
cd /p/openmp
OUT=/p/openmp/manylinux-out; mkdir -p $OUT
WSP_OPENMP=libomp WSP_LIBOMP_DIR=$W/libomp-install/lib CARGO_TARGET_DIR=$W/t-dyn cargo build --release 2>&1 | tail -2
mkdir -p $OUT/dyn $OUT/static; cp $W/t-dyn/release/{libwsp_native.so,wsp} $OUT/dyn/
RUSTFLAGS="-C link-arg=-static-libgcc" WSP_STATIC_CXX=1 WSP_OPENMP=libomp WSP_LIBOMP_DIR=$W/libomp-install/lib CARGO_TARGET_DIR=$W/t-static cargo build --release 2>&1 | tail -12
cp $W/t-static/release/{libwsp_native.so,wsp} $OUT/static/
chmod -R a+rwX $OUT
