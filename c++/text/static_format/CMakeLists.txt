eaux_header_library(eaux_text_static_format eaux::text::static_format)
target_link_libraries(eaux_text_static_format INTERFACE eaux::text::ascii eaux::text::unicode)

# The SIMD path of simd_to needs AVX2 and FMA on x86-64 (NEON is always there on arm64). The
# library never adds these flags to its users; this option turns them on for the tests and the
# benchmark only. Without it an x86-64 build runs simd_to on the scalar path.
option(EAUX_STATIC_FORMAT_AVX2 "Compile the static_format tests and benchmark with AVX2 and FMA" OFF)
set(EAUX_STATIC_FORMAT_SIMD_FLAGS)
if(EAUX_STATIC_FORMAT_AVX2)
  if(MSVC)
    set(EAUX_STATIC_FORMAT_SIMD_FLAGS /arch:AVX2)
  else()
    set(EAUX_STATIC_FORMAT_SIMD_FLAGS -mavx2 -mfma)
  endif()
endif()

if(EAUX_BUILD_TESTS)
  eaux_doctest(eaux_text_static_format_tests
    SOURCES
      tests/parse_test.cpp
      tests/printf_test.cpp
      tests/brace_test.cpp
      tests/text_test.cpp
      tests/user_type_test.cpp
      tests/output_test.cpp
      tests/inlining_test.cpp
      tests/float_chars_test.cpp
      tests/simd_test.cpp
      tests/table_test.cpp
    LIBRARIES eaux::text::static_format)
  target_compile_options(eaux_text_static_format_tests PRIVATE ${EAUX_STATIC_FORMAT_SIMD_FLAGS})
  # With AVX2 asked for, the tests must not compile if the SIMD path is left out.
  if(EAUX_STATIC_FORMAT_AVX2)
    target_compile_definitions(eaux_text_static_format_tests PRIVATE EAUX_STATIC_FORMAT_EXPECT_AVX2)
  endif()
  # Depth limits below the stress test's 64 arguments and 129 segments: recursing per argument
  # or per segment stops it compiling. MSVC has no template-depth switch, so there only the
  # constexpr limit applies.
  eaux_doctest(eaux_text_static_format_stress
    SOURCES tests/stress_test.cpp
    LIBRARIES eaux::text::static_format)
  if(MSVC)
    target_compile_options(eaux_text_static_format_stress PRIVATE /constexpr:depth40)
  else()
    target_compile_options(eaux_text_static_format_stress PRIVATE -ftemplate-depth=40 -fconstexpr-depth=40)
  endif()
  eaux_compile_fail_tests(eaux_text_static_format ${CMAKE_CURRENT_SOURCE_DIR}/tests/fail
    LIBRARIES eaux::text::static_format)
endif()

if(EAUX_BUILD_BENCH)
  add_subdirectory(bench)
endif()
