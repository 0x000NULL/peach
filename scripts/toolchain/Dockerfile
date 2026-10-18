# Peach's test-program toolchain (CLEAN-ROOM: GPL tools, our MIT programs, nothing linked from
# them): binutils + gcc for sh-elf (the SH-2), built from GNU's signed release tarballs, and
# Debian's m68k-linux-gnu cross gcc for the 68000 sound programs (used freestanding). No newlib,
# no libgcc: our runtime (tests/roms/common) provides what the programs need.
#
# Built by scripts/build-toolchain.sh, which checks the tarballs' sha256 against
# scripts/rom-toolchain-pin.txt first. The base image and the Debian snapshot are pinned there too.
ARG BASE
FROM ${BASE}
ARG SNAPSHOT
ARG BINUTILS
ARG GCC

RUN echo "deb [check-valid-until=no] http://snapshot.debian.org/archive/debian/${SNAPSHOT} bookworm main" > /etc/apt/sources.list \
 && rm -f /etc/apt/sources.list.d/debian.sources \
 && apt-get -qq -o Acquire::Retries=5 update \
 && DEBIAN_FRONTEND=noninteractive apt-get -qq -o Acquire::Retries=5 install -y --no-install-recommends \
      build-essential bison flex texinfo xz-utils libgmp-dev libmpfr-dev libmpc-dev \
      gcc-m68k-linux-gnu binutils-m68k-linux-gnu >/dev/null \
 && rm -rf /var/lib/apt/lists/*

COPY ${BINUTILS}.tar.xz ${GCC}.tar.xz /build/
WORKDIR /build
RUN tar xf ${BINUTILS}.tar.xz && mkdir b && cd b \
 && ../${BINUTILS}/configure --target=sh-elf --prefix=/opt/sh-elf --disable-nls --disable-werror --disable-gdb --disable-sim >/dev/null \
 && make -j"$(nproc)" >/dev/null && make install >/dev/null \
 && cd /build && rm -rf b ${BINUTILS} ${BINUTILS}.tar.xz
ENV PATH=/opt/sh-elf/bin:${PATH}
RUN tar xf ${GCC}.tar.xz && mkdir g && cd g \
 && ../${GCC}/configure --target=sh-elf --prefix=/opt/sh-elf --enable-languages=c --without-headers \
      --disable-nls --disable-libssp --disable-multilib --with-cpu=m2 --disable-shared --disable-threads >/dev/null \
 && make -j"$(nproc)" all-gcc >/dev/null && make install-gcc >/dev/null \
 && cd /build && rm -rf g ${GCC} ${GCC}.tar.xz
WORKDIR /src
