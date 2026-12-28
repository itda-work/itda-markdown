//! 타입을 열쇠로 하는 저장소. goldmark 의 `ContextKey`·`Document.Meta` 자리다.

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// 타입마다 값 하나를 둔다. 확장은 자기 타입을 하나 만들어 상태를 둔다.
#[derive(Default)]
pub struct Store(HashMap<TypeId, Box<dyn Any>>);

impl Store {
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn get_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.0.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }

    /// 없으면 기본값을 넣고 낸다.
    pub fn entry<T: Default + 'static>(&mut self) -> &mut T {
        self.0.entry(TypeId::of::<T>()).or_insert_with(|| Box::new(T::default())).downcast_mut().expect("TypeId 와 타입이 다름")
    }

    /// 넣고 앞의 값을 낸다.
    pub fn insert<T: 'static>(&mut self, v: T) -> Option<T> {
        self.0.insert(TypeId::of::<T>(), Box::new(v)).and_then(|b| b.downcast().ok()).map(|b| *b)
    }

    /// 꺼낸다. 트리와 상태를 함께 고칠 때는 꺼내 쓰고 다시 넣는다.
    pub fn remove<T: 'static>(&mut self) -> Option<T> {
        self.0.remove(&TypeId::of::<T>()).and_then(|b| b.downcast().ok()).map(|b| *b)
    }
}
