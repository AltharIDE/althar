// A Vulkan layer that says the device is lost, once, each time the file $LOSE_DEVICE is there.
#include <vulkan/vulkan.h>
#include <vulkan/vk_layer.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <unistd.h>
static PFN_vkGetInstanceProcAddr gipa; static PFN_vkGetDeviceProcAddr gdpa;
#define MAX 64
static struct { void *key; PFN_vkGetDeviceProcAddr gdpa; PFN_vkQueueSubmit s; PFN_vkQueueSubmit2 s2; PFN_vkQueuePresentKHR p; int lost; } devs[MAX]; static int n;
#define KEY(h) (*(void**)(h))
static int at(void *h){ for(int i=n-1;i>=0;i--) if(devs[i].key==KEY(h)) return i; return 0; }
static int lost(int i){ const char *f=getenv("LOSE_DEVICE"); if(devs[i].lost) return 1; if(f&&unlink(f)==0){ devs[i].lost=1; fprintf(stderr,"LAYER: device lost\n"); } return devs[i].lost; }
static VKAPI_ATTR VkResult VKAPI_CALL submit(VkQueue q,uint32_t c,const VkSubmitInfo*s,VkFence f){int i=at(q);return lost(i)?VK_ERROR_DEVICE_LOST:devs[i].s(q,c,s,f);}
static VKAPI_ATTR VkResult VKAPI_CALL submit2(VkQueue q,uint32_t c,const VkSubmitInfo2*s,VkFence f){int i=at(q);return lost(i)?VK_ERROR_DEVICE_LOST:devs[i].s2(q,c,s,f);}
static VKAPI_ATTR VkResult VKAPI_CALL present(VkQueue q,const VkPresentInfoKHR*p){int i=at(q);return lost(i)?VK_ERROR_DEVICE_LOST:devs[i].p(q,p);}
static VKAPI_ATTR VkResult VKAPI_CALL createDevice(VkPhysicalDevice g,const VkDeviceCreateInfo*ci,const VkAllocationCallbacks*a,VkDevice*d){
  VkLayerDeviceCreateInfo*l=(void*)ci->pNext; while(l&&!(l->sType==VK_STRUCTURE_TYPE_LOADER_DEVICE_CREATE_INFO&&l->function==VK_LAYER_LINK_INFO)) l=(void*)l->pNext;
  PFN_vkGetInstanceProcAddr gi=l->u.pLayerInfo->pfnNextGetInstanceProcAddr; PFN_vkGetDeviceProcAddr gd=l->u.pLayerInfo->pfnNextGetDeviceProcAddr; l->u.pLayerInfo=l->u.pLayerInfo->pNext;
  VkResult r=((PFN_vkCreateDevice)gi(NULL,"vkCreateDevice"))(g,ci,a,d); if(r) return r;
  int i=n++%MAX; devs[i].key=KEY(*d); devs[i].gdpa=gd; devs[i].lost=0; devs[i].s=(void*)gd(*d,"vkQueueSubmit"); devs[i].s2=(void*)gd(*d,"vkQueueSubmit2"); if(!devs[i].s2) devs[i].s2=(void*)gd(*d,"vkQueueSubmit2KHR"); devs[i].p=(void*)gd(*d,"vkQueuePresentKHR"); gdpa=gd; fprintf(stderr,"LAYER: device %d made\n",n); return r;}
static VKAPI_ATTR VkResult VKAPI_CALL createInstance(const VkInstanceCreateInfo*ci,const VkAllocationCallbacks*a,VkInstance*in){
  VkLayerInstanceCreateInfo*l=(void*)ci->pNext; while(l&&!(l->sType==VK_STRUCTURE_TYPE_LOADER_INSTANCE_CREATE_INFO&&l->function==VK_LAYER_LINK_INFO)) l=(void*)l->pNext;
  gipa=l->u.pLayerInfo->pfnNextGetInstanceProcAddr; l->u.pLayerInfo=l->u.pLayerInfo->pNext; return ((PFN_vkCreateInstance)gipa(NULL,"vkCreateInstance"))(ci,a,in);}
static PFN_vkVoidFunction mine(const char*s);
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL lose_gdpa(VkDevice d,const char*s){PFN_vkVoidFunction f=mine(s);if(f&&strcmp(s,"vkCreateInstance")&&strcmp(s,"vkCreateDevice"))return f;return devs[at(d)].gdpa(d,s);}
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL lose_gipa(VkInstance i,const char*s){PFN_vkVoidFunction f=mine(s);if(f)return f;return gipa?gipa(i,s):NULL;}
static PFN_vkVoidFunction mine(const char*s){
#define M(a,b) if(!strcmp(s,a)) return (PFN_vkVoidFunction)b;
M("vkGetInstanceProcAddr",lose_gipa) M("vkGetDeviceProcAddr",lose_gdpa) M("vkCreateInstance",createInstance) M("vkCreateDevice",createDevice) M("vkQueueSubmit",submit) M("vkQueueSubmit2",submit2) M("vkQueueSubmit2KHR",submit2) M("vkQueuePresentKHR",present) return NULL;}
