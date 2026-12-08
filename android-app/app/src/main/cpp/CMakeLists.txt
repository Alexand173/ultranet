cmake_minimum_required(VERSION 3.22.1)
project(ultranetcrypto C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)

set(ULTRA_CRYPTO_ROOT "${CMAKE_CURRENT_LIST_DIR}/../../../../../website/crypto/ultra-dilithium5")
set(DILITHIUM_ROOT "${ULTRA_CRYPTO_ROOT}/pqclean/crypto_sign/dilithium5/clean")
set(COMMON_ROOT "${ULTRA_CRYPTO_ROOT}/pqclean/common")

add_library(ultranetcrypto SHARED
    ultranet_crypto_jni.c
    ultranet_seeded_random.c
    "${ULTRA_CRYPTO_ROOT}/ultra_dilithium5.c"
    "${COMMON_ROOT}/fips202.c"
    "${DILITHIUM_ROOT}/ntt.c"
    "${DILITHIUM_ROOT}/packing.c"
    "${DILITHIUM_ROOT}/poly.c"
    "${DILITHIUM_ROOT}/polyvec.c"
    "${DILITHIUM_ROOT}/reduce.c"
    "${DILITHIUM_ROOT}/rounding.c"
    "${DILITHIUM_ROOT}/sign.c"
    "${DILITHIUM_ROOT}/symmetric-shake.c"
)

target_include_directories(ultranetcrypto PRIVATE
    "${ULTRA_CRYPTO_ROOT}"
    "${COMMON_ROOT}"
    "${DILITHIUM_ROOT}"
)

target_compile_options(ultranetcrypto PRIVATE -O2 -fstack-protector-strong -fno-builtin-memset)
