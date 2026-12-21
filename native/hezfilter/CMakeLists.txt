cmake_minimum_required(VERSION 3.16)
project(hezfilter LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_library(hezfilter STATIC src/hezfilter.cpp)
target_include_directories(hezfilter PUBLIC include)

# Cargo builds this library itself through core/build.rs (cc crate). This file
# exists so the engine can also be built and tested standalone, e.g. on CI:
#   cmake -S native/hezfilter -B build/hezfilter && cmake --build build/hezfilter
if(MSVC)
  target_compile_options(hezfilter PRIVATE /O2 /W4)
else()
  target_compile_options(hezfilter PRIVATE -O2 -Wall -Wextra)
endif()
