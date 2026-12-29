"""Builds Theater Puppet for Android into build/theater-puppet-phone-<version>.apk
(Cargo.toml's version; the asset Theater Installer installs from), with the
Android SDK's own tools (no Gradle, no Android Studio).

    python build.py            phones (arm64) and the emulator (x86_64)
    python build.py --install  then installs it with adb and starts it

Needs: the Android SDK (ANDROID_HOME, or %LOCALAPPDATA%\\Android\\Sdk) with
build-tools, platforms;android-34 and an NDK; a JDK (keytool); Rust with the
aarch64-linux-android and x86_64-linux-android targets, and cargo-ndk.
"""
import glob
import os
import re
import shutil
import subprocess
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
BUILD = os.path.join(HERE, "build")
EXE = ".exe" if os.name == "nt" else ""
BAT = ".bat" if os.name == "nt" else ""


def sdk():
    for v in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        if os.environ.get(v):
            return os.environ[v]
    return os.path.join(os.environ.get("LOCALAPPDATA", ""), "Android", "Sdk")


def newest(pattern):
    found = sorted(glob.glob(pattern))
    if not found:
        sys.exit(f"Not found: {pattern}")
    return found[-1]


def run(*args, **kw):
    print(">", " ".join(os.path.basename(a) if i == 0 else a for i, a in enumerate(args)))
    subprocess.run(args, check=True, **kw)


def version():
    """Cargo.toml's version: the app's (versionName), and as a number that
    grows with it (versionCode: 0.1.2 is 102, 1.0.0 is 10000)"""
    text = open(os.path.join(HERE, "Cargo.toml"), encoding="utf-8").read()
    name = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M).group(1)
    major, minor, patch = (int(x) for x in re.match(r"(\d+)\.(\d+)\.(\d+)", name).groups())
    return name, major * 10000 + minor * 100 + patch


def main():
    root = sdk()
    name, code = version()
    tools = newest(os.path.join(root, "build-tools", "*"))
    android_jar = newest(os.path.join(root, "platforms", "android-*", "android.jar"))
    env = dict(os.environ)
    env.setdefault("ANDROID_NDK_HOME", newest(os.path.join(root, "ndk", "*")))
    java_home = env.get("JAVA_HOME") or os.path.join(os.environ.get("LOCALAPPDATA", ""), "Android", "jdk17")

    shutil.rmtree(BUILD, ignore_errors=True)
    libs = os.path.join(BUILD, "lib")
    run("cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64", "-P", "26", "-o", libs, "build", "--release", cwd=HERE, env=env)

    unsigned = os.path.join(BUILD, "unsigned.apk")
    run(os.path.join(tools, "aapt2" + EXE), "link", "-o", unsigned, "--manifest", os.path.join(HERE, "AndroidManifest.xml"), "-I", android_jar,
        "--version-name", name, "--version-code", str(code), "--replace-version")
    with zipfile.ZipFile(unsigned, "a", zipfile.ZIP_DEFLATED) as apk:
        for so in glob.glob(os.path.join(libs, "*", "*.so")):
            abi = os.path.basename(os.path.dirname(so))
            apk.write(so, f"lib/{abi}/{os.path.basename(so)}")

    aligned = os.path.join(BUILD, "aligned.apk")
    run(os.path.join(tools, "zipalign" + EXE), "-p", "-f", "4", unsigned, aligned)

    # Signed with this computer's debug key (made once, as Android Studio does)
    keystore = os.path.join(os.path.expanduser("~"), ".android", "debug.keystore")
    if not os.path.exists(keystore):
        os.makedirs(os.path.dirname(keystore), exist_ok=True)
        run(os.path.join(java_home, "bin", "keytool" + EXE), "-genkeypair", "-keystore", keystore, "-storepass", "android",
            "-alias", "androiddebugkey", "-keypass", "android", "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000",
            "-dname", "CN=Android Debug,O=Android,C=US")
    # Named as Theater-Releases' release asset (theater-puppet-phone-v<version>)
    apk = os.path.join(BUILD, f"theater-puppet-phone-{name}.apk")
    run(os.path.join(tools, "apksigner" + BAT), "sign", "--ks", keystore, "--ks-pass", "pass:android", "--out", apk, aligned,
        env=dict(env, JAVA_HOME=java_home))
    for f in (unsigned, aligned):
        os.remove(f)
    print("Built", apk)

    if "--install" in sys.argv:
        adb = os.path.join(root, "platform-tools", "adb" + EXE)
        run(adb, "install", "-r", apk)
        run(adb, "shell", "am", "start", "-n", "com.theater.puppet/android.app.NativeActivity")


if __name__ == "__main__":
    main()
