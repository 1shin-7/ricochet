#include <jni.h>
#include <stdint.h>

void *ricochet_buffer(JNIEnv *env, jobject buffer, int32_t size) {
    if (!buffer || size <= 0 || (*env)->GetDirectBufferCapacity(env, buffer) < size) return NULL;
    return (*env)->GetDirectBufferAddress(env, buffer);
}
