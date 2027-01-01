// Isolated research driver. No target words are provided to the recognizer.
#include "swipekb/swipe_engine.hpp"
#include <chrono>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <cmath>
#include <cstring>
using namespace swipekb;
using Clock=std::chrono::steady_clock;
template<class T>T read(std::istream& in){T v{};in.read(reinterpret_cast<char*>(&v),sizeof(v));if(!in)throw std::runtime_error("truncated cases");return v;}
int main(int argc,char**argv){
 if(argc!=7){std::cerr<<"model words layout cases mode output_vocab\n";return 2;}
 SwipeEngine engine;auto start=Clock::now();
 if(!engine.loadLayout(argv[3])||!engine.loadWords(argv[2]))return 3;
 auto lexus=std::chrono::duration<double,std::micro>(Clock::now()-start).count();start=Clock::now();
 if(!engine.loadModel(argv[1]))return 4;
 auto modelus=std::chrono::duration<double,std::micro>(Clock::now()-start).count();
 if(std::string(argv[5])=="model-only")engine.params.geoWeight=0;
 else if(std::string(argv[5])!="hybrid")return 5;
 std::ofstream vocab(argv[6]);for(uint32_t w=0;w<engine.lexicon().wordCount();++w)vocab<<engine.lexicon().text(w)<<'\n';
 std::cerr<<"lexicon_words="<<engine.lexicon().wordCount()<<" lexicon_nodes="<<engine.lexicon().nodeCount()<<" lexicon_load_us="<<lexus<<" model_load_us="<<modelus<<" beam="<<engine.params.beam.beam<<" keys_per_step="<<engine.params.beam.keysPerStep<<" freq_weight="<<engine.params.freqWeight<<" geometry_weight="<<engine.params.geoWeight<<'\n';
 std::ifstream input(argv[4],std::ios::binary);char magic[8];input.read(magic,8);bool perRow=!std::memcmp(magic,"FUMOSW02",8);if(!perRow&&std::memcmp(magic,"FUMOSW01",8))return 6;
 auto count=read<uint32_t>(input);
 for(uint32_t r=0;r<count;++r){auto row=read<uint32_t>(input);auto aspect=read<float>(input);auto n=read<uint32_t>(input);if(n>10000)return 7;
  if(perRow){auto k=read<uint32_t>(input);if(k>256)return 8;
   std::vector<SwipeKey> keys;keys.reserve(k);
   for(uint32_t i=0;i<k;++i){auto label=read<uint32_t>(input);auto x=read<float>(input);auto y=read<float>(input);auto w=read<float>(input);auto h=read<float>(input);
    if(k!=engine.layout().size()||label!=engine.layout().keys()[i].label||!std::isfinite(x)||!std::isfinite(y)||!std::isfinite(w)||!std::isfinite(h)||w<=0||h<=0)return 9;
    keys.push_back({char32_t(label),x,y,w,h});}
   // Vocabulary IDs stay identical; only the runtime physical rectangles change.
   // GeoDecoder references the layout object, and its buckets depend on IDs only.
   if(k)engine.setLayout(SwipeLayout(std::move(keys)));
  }
  std::vector<SwipePoint> points;points.reserve(n);bool finite=std::isfinite(aspect)&&aspect>0;
  for(uint32_t i=0;i<n;++i){auto x=read<float>(input);auto y=read<float>(input);auto t=read<double>(input);points.push_back({x,y,t});finite&=std::isfinite(x)&&std::isfinite(y)&&std::isfinite(t);}
  auto began=Clock::now();auto guesses=finite?engine.decode(points,aspect,10):std::vector<SwipeCandidate>{};
  auto us=std::chrono::duration<double,std::micro>(Clock::now()-began).count();
  std::cout<<row<<'\t'<<us;for(auto&guess:guesses)std::cout<<'\t'<<engine.lexicon().text(guess.word);std::cout<<'\n';
 }
}
