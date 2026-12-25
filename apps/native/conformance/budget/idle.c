/*
 * What a software graphics driver holds of its own with nothing asked of it, in kB (memory.ts, `idleOf`): this process's
 * private memory with the driver loaded and an instance, a device and its queue made, as wgpu makes them, less the same
 * process's before. No pipeline, texture or buffer is made: those are what an app asks for.
 *
 *   idle <libvulkan_lvp.so, or another Vulkan driver's library>
 *
 * Vulkan's types are said here by hand, those few it takes, as its headers aren't on a runner.
 */
#include <dlfcn.h>
#include <malloc.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef void *Handle;
typedef void (*Any)(void);
typedef Any (*Proc)(Handle, const char *);

typedef struct { int32_t type; const void *next; const char *app; uint32_t appVersion; const char *engine; uint32_t engineVersion; uint32_t api; } App;
typedef struct { int32_t type; const void *next; uint32_t flags; const App *app; uint32_t layers; const char *const *layerNames; uint32_t extensions; const char *const *extensionNames; } InstanceInfo;
typedef struct { int32_t type; const void *next; uint32_t flags; uint32_t family; uint32_t count; const float *priorities; } QueueInfo;
typedef struct { int32_t type; const void *next; uint32_t flags; uint32_t queues; const QueueInfo *queueInfos; uint32_t layers; const char *const *layerNames; uint32_t extensions; const char *const *extensionNames; const void *features; } DeviceInfo;

/** What is this process's own: its heaps and stacks, and what it wrote over of files'. */
static long own(void) {
  FILE *said = fopen("/proc/self/smaps_rollup", "r");
  char line[256];
  long kb = -1;
  while (said != NULL && fgets(line, sizeof line, said) != NULL)
    if (sscanf(line, "Anonymous: %ld", &kb) == 1) break;
  if (said != NULL) fclose(said);
  return kb;
}

static int fails(const char *what) {
  fprintf(stderr, "idle: %s\n", what);
  return 1;
}

int main(int count, char **args) {
  if (count != 2) return fails("which driver?");
  own();
  const long before = own();
  void *driver = dlopen(args[1], RTLD_NOW | RTLD_LOCAL);
  if (driver == NULL) return fails(dlerror());
  int32_t (*negotiate)(uint32_t *) = (int32_t (*)(uint32_t *))dlsym(driver, "vk_icdNegotiateLoaderICDInterfaceVersion");
  uint32_t version = 5;
  if (negotiate != NULL) negotiate(&version);
  const Proc find = (Proc)dlsym(driver, "vk_icdGetInstanceProcAddr");
  if (find == NULL) return fails("not a Vulkan driver");

  /* Vulkan 1.3, the most wgpu asks for. */
  const App app = {0, NULL, "idle", 0, "idle", 0, (1u << 22) | (3u << 12)};
  const InstanceInfo instanceInfo = {1, NULL, 0, &app, 0, NULL, 0, NULL};
  Handle instance = NULL;
  if (((int32_t (*)(const InstanceInfo *, const void *, Handle *))find(NULL, "vkCreateInstance"))(&instanceInfo, NULL, &instance) != 0)
    return fails("no instance");
  uint32_t one = 1;
  Handle adapter = NULL;
  ((int32_t (*)(Handle, uint32_t *, Handle *))find(instance, "vkEnumeratePhysicalDevices"))(instance, &one, &adapter);
  if (adapter == NULL) return fails("no adapter");
  const float priority = 1;
  const QueueInfo queueInfo = {2, NULL, 0, 0, 1, &priority};
  const DeviceInfo deviceInfo = {3, NULL, 0, 1, &queueInfo, 0, NULL, 0, NULL, NULL};
  Handle device = NULL;
  if (((int32_t (*)(Handle, const DeviceInfo *, const void *, Handle *))find(instance, "vkCreateDevice"))(adapter, &deviceInfo, NULL, &device) != 0)
    return fails("no device");
  Handle queue = NULL;
  ((void (*)(Handle, uint32_t, uint32_t, Handle *))find(instance, "vkGetDeviceQueue"))(device, 0, 0, &queue);

  /* What making it took and freed goes back, as the app gives it back once settled (crates/app/src/freed.rs). */
  malloc_trim(0);
  const long after = own();
  if (before < 0 || after < 0) return fails("the kernel doesn't say what is this process's own");
  printf("%ld\n", after - before);
  return 0;
}
