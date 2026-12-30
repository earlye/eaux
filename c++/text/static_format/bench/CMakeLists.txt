include(FetchContent)

set(BENCHMARK_ENABLE_TESTING OFF CACHE BOOL "" FORCE)
set(BENCHMARK_ENABLE_INSTALL OFF CACHE BOOL "" FORCE)
set(BENCHMARK_ENABLE_WERROR OFF CACHE BOOL "" FORCE)
set(BENCHMARK_INSTALL_DOCS OFF CACHE BOOL "" FORCE)
set(FMT_INSTALL OFF CACHE BOOL "" FORCE)

FetchContent_Declare(benchmark
  URL https://github.com/google/benchmark/archive/refs/tags/v1.10.0.tar.gz
  URL_HASH SHA256=acc5c7c0fbed855c4aaa2d7c3c36fb82b0c15c28f4e151e3f679c2fc0aa404af
  DOWNLOAD_EXTRACT_TIMESTAMP ON
  SYSTEM)
FetchContent_Declare(fmt
  URL https://github.com/fmtlib/fmt/archive/refs/tags/12.2.0.tar.gz
  URL_HASH SHA256=8b852bb5aa6e7d8564f9e81394055395dd1d1936d38dfd3a17792a02bebd7af0
  DOWNLOAD_EXTRACT_TIMESTAMP ON
  SYSTEM)
FetchContent_MakeAvailable(benchmark fmt)

add_executable(eaux_text_static_format_bench bench.cpp)
target_link_libraries(eaux_text_static_format_bench PRIVATE
  eaux::text::static_format benchmark::benchmark_main fmt::fmt)
eaux_target_warnings(eaux_text_static_format_bench)
target_compile_options(eaux_text_static_format_bench PRIVATE ${EAUX_STATIC_FORMAT_SIMD_FLAGS})

# The inlining preset the to() and str() cases use: default_policy, all_inline, all_outline or
# compiler_decides. record.py leaves it at the default.
set(EAUX_STATIC_FORMAT_BENCH_INLINING default_policy CACHE STRING "static_format inlining preset to benchmark")
target_compile_definitions(eaux_text_static_format_bench PRIVATE
  EAUX_BENCH_INLINING=${EAUX_STATIC_FORMAT_BENCH_INLINING})
