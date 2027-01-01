// Research-only ORT C API benchmark. Runtime/model/feature fixtures are explicit
// arguments; no target words, network requests or production initialization.
#include "onnxruntime_c_api.h"
#include <dlfcn.h>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <vector>
using Clock=std::chrono::steady_clock;
template<class T>T read(std::istream&f){T x{};f.read(reinterpret_cast<char*>(&x),sizeof(x));if(!f)throw std::runtime_error("truncated fixture");return x;}
int main(int argc,char**argv){
 if(argc!=4){std::cerr<<"runtime.so trunk.onnx features.bin\n";return 2;}
 void* library=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL);if(!library){std::cerr<<dlerror()<<'\n';return 3;}
 auto base_fn=reinterpret_cast<const OrtApiBase*(*)()>(dlsym(library,"OrtGetApiBase"));if(!base_fn)return 4;
 const auto*base=base_fn();const auto*api=base->GetApi(ORT_API_VERSION);if(!api)return 5;
 auto check=[&](OrtStatus*s){if(s){std::string msg=api->GetErrorMessage(s);api->ReleaseStatus(s);throw std::runtime_error(msg);}};
 OrtEnv*env=nullptr;OrtSessionOptions*opts=nullptr;OrtSession*session=nullptr;OrtMemoryInfo*memory=nullptr;
 try{
  auto start=Clock::now();check(api->CreateEnv(ORT_LOGGING_LEVEL_WARNING,"fumo-gesture-audit",&env));check(api->CreateSessionOptions(&opts));
  check(api->SetIntraOpNumThreads(opts,1));check(api->SetInterOpNumThreads(opts,1));check(api->SetSessionExecutionMode(opts,ORT_SEQUENTIAL));
  check(api->SetSessionGraphOptimizationLevel(opts,ORT_ENABLE_ALL));check(api->AddSessionConfigEntry(opts,"session.intra_op.allow_spinning","0"));
  check(api->CreateSession(env,argv[2],opts,&session));check(api->CreateCpuMemoryInfo(OrtArenaAllocator,OrtMemTypeDefault,&memory));
  auto loadus=std::chrono::duration<double,std::micro>(Clock::now()-start).count();
  std::cerr<<"runtime="<<base->GetVersionString()<<" api="<<ORT_API_VERSION<<" cold_session_us="<<loadus<<" threads=1\n";
  std::ifstream f(argv[3],std::ios::binary);char magic[8];f.read(magic,8);if(std::memcmp(magic,"FUMOTCN1",8))throw std::runtime_error("bad fixture");
  auto count=read<uint32_t>(f);if(!count||count>10000)throw std::runtime_error("case count");
  const char*in_names[]={"features"};const char*out_names[]={"coefficients","gate_logits"};const int64_t shape[]={1,8,64};
  float maxerror=0;
  for(uint32_t row=0;row<count;++row){
   std::vector<float>features(512),expected(32*65);f.read(reinterpret_cast<char*>(features.data()),features.size()*4);f.read(reinterpret_cast<char*>(expected.data()),expected.size()*4);if(!f)throw std::runtime_error("short fixture");
   OrtValue*input=nullptr;OrtValue*output[2]={nullptr,nullptr};
   check(api->CreateTensorWithDataAsOrtValue(memory,features.data(),features.size()*4,shape,3,ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,&input));
   const OrtValue*inputs[]={input};start=Clock::now();auto status=api->Run(session,nullptr,in_names,inputs,1,out_names,2,output);
   auto elapsed=std::chrono::duration<double,std::micro>(Clock::now()-start).count();api->ReleaseValue(input);check(status);
   for(int j=0;j<2;++j){float*actual=nullptr;check(api->GetTensorMutableData(output[j],reinterpret_cast<void**>(&actual)));size_t n=j?32:32*64;
    for(size_t i=0;i<n;++i){float d=std::abs(actual[i]-expected[(j?32*64:0)+i]);if(!std::isfinite(d))throw std::runtime_error("nonfinite result");maxerror=std::max(maxerror,d);}
    api->ReleaseValue(output[j]);}
   std::cout<<row<<'\t'<<elapsed<<'\n';
  }
  std::cerr<<"max_abs_error="<<maxerror<<'\n';if(maxerror>0.001)throw std::runtime_error("numerical parity failure");
  api->ReleaseMemoryInfo(memory);api->ReleaseSession(session);api->ReleaseSessionOptions(opts);api->ReleaseEnv(env);dlclose(library);return 0;
 }catch(const std::exception&e){std::cerr<<e.what()<<'\n';if(memory)api->ReleaseMemoryInfo(memory);if(session)api->ReleaseSession(session);if(opts)api->ReleaseSessionOptions(opts);if(env)api->ReleaseEnv(env);dlclose(library);return 10;}
}
