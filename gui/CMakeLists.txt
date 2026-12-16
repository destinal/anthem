cmake_minimum_required(VERSION 3.21)
project(anthem-gui VERSION 0.1.0 LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
find_package(Qt6 REQUIRED COMPONENTS Widgets Concurrent OpenGL OpenGLWidgets)
# the desktop's light or dark preference (appearance.h), asked of the desktop portal: with Qt D-Bus where it is
# there (Qt Gui itself uses it on Linux, so a package has it already); without it, GTK_THEME only
find_package(Qt6 QUIET COMPONENTS DBus)

# anthem-core through its C interface (host/ffi), built by cargo
set(ANTHEM_HOST ${CMAKE_SOURCE_DIR}/../host)
# (ANTHEM_CARGO_TARGET: another cargo target directory, for a build that must not replace host/target's programs)
set(ANTHEM_CARGO_TARGET ${ANTHEM_HOST}/target CACHE PATH "cargo's target directory for the host library")
set(ANTHEM_FFI_LIB ${ANTHEM_CARGO_TARGET}/release/${CMAKE_STATIC_LIBRARY_PREFIX}anthem_ffi${CMAKE_STATIC_LIBRARY_SUFFIX})
# always ask cargo (it is a no-op when nothing changed), so library edits reach the window
add_custom_target(anthem_ffi_build
  COMMAND cargo build --release --target-dir ${ANTHEM_CARGO_TARGET} -p anthem-ffi -p anthem
  WORKING_DIRECTORY ${ANTHEM_HOST}
  BYPRODUCTS ${ANTHEM_FFI_LIB}
  COMMENT "cargo build anthem-ffi" VERBATIM)

set(SOURCES main.cpp env.h widgets.h shell.h appearance.h actions.h quit.h overview.h settings.h logview.h
    newmachine.h machinewindow.h terminal.h files.h laptop.h wizard.h icon.h)

qt_add_executable(anthem-gui ${SOURCES})
add_dependencies(anthem-gui anthem_ffi_build)
target_compile_definitions(anthem-gui PRIVATE ANTHEM_GUI_VERSION="${PROJECT_VERSION}")
target_compile_options(anthem-gui PRIVATE -Wall -Wextra -Wpedantic)
# as C++17: what only C++20 allows is an error here, not first with another compiler
# (where the compiler has the option)
include(CheckCXXCompilerFlag)
check_cxx_compiler_flag(-Werror=c++20-extensions ANTHEM_HAS_CXX20_EXTENSIONS_WARNING)
if(ANTHEM_HAS_CXX20_EXTENSIONS_WARNING)
  target_compile_options(anthem-gui PRIVATE -Werror=c++20-extensions)
endif()
target_include_directories(anthem-gui PRIVATE ${ANTHEM_HOST}/ffi/include)
target_link_libraries(anthem-gui PRIVATE Qt6::Widgets Qt6::Concurrent Qt6::OpenGL Qt6::OpenGLWidgets ${ANTHEM_FFI_LIB})
if(TARGET Qt6::DBus)
  target_compile_definitions(anthem-gui PRIVATE ANTHEM_DBUS)
  target_link_libraries(anthem-gui PRIVATE Qt6::DBus)
endif()
target_link_libraries(anthem-gui PRIVATE pthread dl m)

include(GNUInstallDirs)
install(TARGETS anthem-gui RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES packaging/anthem.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES packaging/anthem.png DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/256x256/apps)
