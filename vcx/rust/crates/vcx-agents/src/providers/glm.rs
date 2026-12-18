//! GLM through the Z.ai API: the connection every site shares, with its own runner.

pub type Connection = std::rc::Rc<super::website::WebConnection>;
